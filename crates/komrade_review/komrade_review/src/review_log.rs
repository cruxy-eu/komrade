//! Everything I wrote about one change: my draft, with its threads and their comments.
//!
//! `docs/specs/domains/reviewing.md` has the rules, under "Stamps" and "Review log".

mod for_agent;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use komrade_kernel::{Address, MessageId, RequestId, SessionAddress, SessionId};
use komrade_review_diff::{Anchor, FilePatch, FileSides, Patch, Placed, Sided, Span};

use crate::change::ChangeId;
use crate::commits::CommitRange;
use crate::event::ChangeHead;
use crate::stamp::{Says, Stamp, StampKind};
use crate::vocabulary::{CommitId, Timestamp};

/// The number of a thread in the log of its change, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThreadId(pub u32);

/// The number of a comment in the log of its change, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommentId(pub u32);

/// Everything I wrote about one change. It is an aggregate root, named by its change.
///
/// Where a thread [sits](Sits) now is worked out from the files, and is no part of what is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewLog {
    change: ChangeId,
    last_thread: u32,
    last_comment: u32,
    threads: BTreeMap<ThreadId, Thread>,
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

/// Who asks to have a thread resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolver {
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
    pub threads: Vec<Thread>,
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
    #[error("comment {} is on its way, and was sent or is not there", comment.0)]
    NotOnItsWay { comment: CommentId },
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
    #[error("there is no comment {} on this change", comment.0)]
    NoSuchComment { comment: CommentId },
    #[error("there is no thread {} on this change", thread.0)]
    NoSuchThread { thread: ThreadId },
    #[error("comment {} is on its way to an agent, so it does not change now", comment.0)]
    OnItsWay { comment: CommentId },
    #[error("comment {} was sent, so it does not change any more", comment.0)]
    WasSent { comment: CommentId },
    #[error("comment {} was not sent, so there is nothing to resolve", comment.0)]
    NotSent { comment: CommentId },
    #[error("comment {} was sent to somebody else", comment.0)]
    SentToAnother { comment: CommentId },
    #[error("comment {} is not resolved", comment.0)]
    NotResolved { comment: CommentId },
    #[error("comment {} did not go from this change, so it cannot come back", comment.0)]
    NeverWent { comment: CommentId },
    #[error(
        "the file of comment {} could not be read, so it is not known where it is now",
        comment.0
    )]
    NotPlaced { comment: CommentId },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TakeError {
    #[error("there is nothing to send")]
    NothingToSend,
    /// It asks for nothing, and goes along with the others.
    #[error("only Keep was set, which asks for nothing by itself")]
    OnlyKeep,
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
    /// Which head of the change `head` is.
    pub placed_at: PlacedAt,
    /// How many bytes one message has at most.
    pub most: usize,
}

impl ReviewLog {
    pub fn new(change: ChangeId) -> Self {
        Self {
            change,
            last_thread: 0,
            last_comment: 0,
            threads: BTreeMap::new(),
            sending: None,
            ended: None,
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
            threads: all,
            sending,
            ended,
        } = parts;
        let (mut threads, mut comments) = (BTreeMap::new(), BTreeSet::new());
        for it in all {
            let (thread, comment) = (it.id, it.comment.id);
            let was_handed_out = (1..=last_thread).contains(&thread.0)
                && (1..=last_comment).contains(&comment.0)
                && it.again.is_none_or(|again| again < comment)
                && comments.insert(comment);
            if it.resolved.is_some() && it.comment.sent.is_none() {
                return Err(ReviewLogError::ResolvedUnsent { thread });
            }
            if !was_handed_out || threads.insert(thread, it).is_some() {
                return Err(ReviewLogError::Number { thread });
            }
        }
        let log = Self {
            change,
            last_thread,
            last_comment,
            threads,
            sending,
            ended,
        };
        let on_its_way = log.sending.iter().flat_map(|it| &it.comments);
        for comment in on_its_way.copied() {
            let thread = log.thread_of(comment);
            if thread.is_none_or(|it| it.comment.sent.is_some()) {
                return Err(ReviewLogError::NotOnItsWay { comment });
            }
        }
        Ok(log)
    }

    pub fn parts(&self) -> ReviewLogParts {
        ReviewLogParts {
            change: self.change.clone(),
            last_thread: self.last_thread,
            last_comment: self.last_comment,
            threads: self.threads.values().cloned().collect(),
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

    pub fn thread_of(&self, comment: CommentId) -> Option<&Thread> {
        self.threads.values().find(|it| it.comment.id == comment)
    }

    pub fn sending(&self) -> Option<&Sending> {
        self.sending.as_ref()
    }

    pub fn stands(&self, thread: &Thread) -> Stands {
        let is_on_its_way = |sending: &Sending| sending.comments.contains(&thread.comment.id);
        if thread.resolved.is_some() {
            Stands::Resolved
        } else if thread.comment.sent.is_some() {
            Stands::Sent
        } else if self.sending.as_ref().is_some_and(is_on_its_way) {
            Stands::OnItsWay
        } else {
            Stands::NotSent
        }
    }

    /// Adds a comment. One of mine on the same place that was not sent says that then too, or goes when the text there
    /// is another one than it was written on.
    pub fn add(&mut self, new: NewComment, places: &mut Places, now: Timestamp) -> Changed {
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
            return Changed {
                thread,
                before: Some(before.clone()),
            };
        }
        if let Some(before) = &before {
            self.take_out(before.id, places);
        }
        let says = on_these_lines(says, &sits);
        let thread = self.write((anchor, written_on, of_head, written_in), says, None, now);
        places.insert(thread.id, sits);
        Changed { thread, before }
    }

    /// Has a comment that was not sent say something else, and returns its thread with what it was before.
    pub fn change_comment(
        &mut self,
        comment: CommentId,
        says: Says,
        places: &Places,
    ) -> Result<Changed, CommentError> {
        let before = self.not_sent(comment)?.clone();
        let says = match (places.get(&before.id), says.kind()) {
            (Some(sits), _) => on_these_lines(says, sits),
            (None, Some(StampKind::Delete | StampKind::PutBack)) => {
                return Err(CommentError::NotPlaced { comment });
            }
            (None, _) => says,
        };
        let mut thread = before.clone();
        thread.comment.says = says;
        self.says_now(&before, &thread);
        self.threads.insert(thread.id, thread.clone());
        Ok(Changed {
            thread,
            before: Some(before),
        })
    }

    /// Takes off a comment that was not sent.
    pub fn delete(
        &mut self,
        comment: CommentId,
        places: &mut Places,
    ) -> Result<Thread, CommentError> {
        let thread = self.not_sent(comment)?.clone();
        self.take_out(thread.id, places);
        Ok(thread)
    }

    /// Puts back a thread that went, under its own numbers. The one on its place that was not sent goes. A client that heard
    /// no answer asks again, so one that is back already stays.
    pub fn restore(
        &mut self,
        thread: Thread,
        sits: Sits,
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
            && thread.resolved.is_none();
        if !went {
            return Err(CommentError::NeverWent { comment });
        }
        let before = self.not_sent_at(&sits, places, None).cloned();
        if let Some(before) = &before {
            self.take_out(before.id, places);
        }
        places.insert(thread.id, sits);
        self.threads.insert(thread.id, thread.clone());
        Ok(Changed { thread, before })
    }

    /// Resolves the thread of a comment that was sent. One that is resolved stays as it is.
    ///
    /// A session resolves what was sent to it, or to its workspace. It knows the number from the message, so one that it
    /// resolves arrived, also while it is on its way.
    pub fn resolve(
        &mut self,
        thread: ThreadId,
        by: &Resolver,
        now: Timestamp,
    ) -> Result<Thread, CommentError> {
        let unknown = CommentError::NoSuchThread { thread };
        let Some(held) = self.threads.get(&thread) else {
            return Err(unknown);
        };
        let comment = held.comment.id;
        let stands = self.stands(held);
        let to = match (&held.comment.sent, &self.sending) {
            (Some(sent), _) => &sent.to,
            (None, Some(sending)) if stands == Stands::OnItsWay => &sending.to,
            (None, _) => return Err(CommentError::NotSent { comment }),
        };
        let by = match by {
            Resolver::Me if stands == Stands::OnItsWay => {
                return Err(CommentError::OnItsWay { comment });
            }
            Resolver::Me => ResolvedBy::Me,
            Resolver::Session { id, address } => match address {
                Some(address) if reaches(to, address) => ResolvedBy::Session(id.clone()),
                Some(_) | None => return Err(CommentError::SentToAnother { comment }),
            },
        };
        if stands == Stands::OnItsWay
            && let Some(sending) = &mut self.sending
        {
            sending.comments.remove(&comment);
            let (request, to) = (sending.request.clone(), sending.to.clone());
            self.mark_sent(
                comment,
                Sent {
                    request,
                    to,
                    message: None,
                },
            );
        }
        // One that is resolved stays as it is.
        self.mark_resolved(thread, by, now);
        self.resolve_keeps(now);
        self.threads.get(&thread).cloned().ok_or(unknown)
    }

    /// Asks again for what a resolved comment asked for: a new one on the same place, which was not sent.
    pub fn ask_again(
        &mut self,
        thread: ThreadId,
        places: &mut Places,
        now: Timestamp,
    ) -> Result<Changed, CommentError> {
        let old = self.threads.get(&thread);
        let old = old.ok_or(CommentError::NoSuchThread { thread })?.clone();
        let comment = old.comment.id;
        if old.resolved.is_none() {
            return Err(CommentError::NotResolved { comment });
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

    /// Puts every comment that was not sent on its way. While some are on their way, it is those again.
    pub fn take_to_send(&mut self, send: ToSend, places: &Places) -> Result<Sending, TakeError> {
        if let Some(sending) = &self.sending {
            return Ok(sending.clone());
        }
        let request = send.request.clone();
        if self.ended.as_ref().is_some_and(|it| it.request == request) {
            return Err(TakeError::RequestUsed { request });
        }
        let threads = self.threads.values();
        let threads: Vec<&Thread> = threads
            .filter(|it| self.stands(it) == Stands::NotSent)
            .collect();
        if threads.is_empty() {
            return Err(TakeError::NothingToSend);
        }
        let mut kinds = threads.iter().map(|it| it.comment.says.kind());
        if kinds.all(|kind| kind == Some(StampKind::Keep)) {
            return Err(TakeError::OnlyKeep);
        }
        let placed = threads.iter().map(|it| {
            let comment = it.comment.id;
            let sits = places.get(&it.id);
            Ok((*it, sits.ok_or(TakeError::NotPlaced { comment })?))
        });
        let text = for_agent::text(&self.change, &send, &placed.collect::<Result<Vec<_>, _>>()?);
        if text.len() > send.most {
            return Err(TakeError::TooLong {
                most: send.most,
                given: text.len(),
            });
        }
        let sending = Sending {
            request: send.request,
            to: send.to,
            text,
            comments: threads.iter().map(|it| it.comment.id).collect(),
        };
        self.sending = Some(sending.clone());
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
            .filter(|it| ended.comments.contains(&it.comment.id))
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
        let of_it = |it: &&Thread| ended.comments.contains(&it.comment.id);
        let was_sent = self.threads.values().any(|it| {
            let sent = it.comment.sent.as_ref();
            sent.is_some_and(|sent| sent.request == *request)
        });
        let not_sent = self.threads.values().filter(of_it);
        let not_sent = not_sent.filter(|it| self.stands(it) == Stands::NotSent);
        let not_sent: Vec<CommentId> = not_sent.map(|it| it.comment.id).collect();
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
    /// was not sent goes, and is not sent.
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
        let done = done.filter(|it| placed_at.decides(it) && is_done(it));
        let done: Vec<(ThreadId, Stands)> = done.map(|it| (it.id, self.stands(it))).collect();
        for (thread, stands) in done {
            match stands {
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
        let done = open(true).filter(|(_, request)| !waited_for.contains(request));
        for (keep, _) in done.collect::<Vec<_>>() {
            self.mark_resolved(keep, ResolvedBy::Itself, now);
        }
    }

    /// The mail refused `comment`. When its place got another one meanwhile, the two become one, unless a stamp or words
    /// would be lost by that: then both stay.
    fn give_way(&mut self, comment: CommentId, places: &mut Places) {
        let Some(refused) = self.thread_of(comment) else {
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

    fn mark_sent(&mut self, comment: CommentId, sent: Sent) {
        let mut threads = self.threads.values_mut();
        if let Some(thread) = threads.find(|it| it.comment.id == comment) {
            thread.comment.sent = Some(sent);
        }
    }

    fn mark_resolved(&mut self, thread: ThreadId, by: ResolvedBy, at: Timestamp) {
        if let Some(thread) = self.threads.get_mut(&thread) {
            thread.resolved.get_or_insert(Resolved { by, at });
        }
    }

    fn not_sent(&self, comment: CommentId) -> Result<&Thread, CommentError> {
        let thread = self.thread_of(comment);
        let thread = thread.ok_or(CommentError::NoSuchComment { comment })?;
        match self.stands(thread) {
            Stands::NotSent => Ok(thread),
            Stands::OnItsWay => Err(CommentError::OnItsWay { comment }),
            Stands::Sent | Stands::Resolved => Err(CommentError::WasSent { comment }),
        }
    }

    /// The thread that was not sent on the place of `sits`, but `except`. One that has no place now is on none.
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
                && places.get(&it.id).is_some_and(|there| {
                    there.placed == Placed::At(place) && there.path == sits.path
                })
        })
    }
}

/// What `one` and `other` say together, or none when they have two stamps or two texts.
fn both(one: &Says, other: &Says) -> Option<Says> {
    let stamp = either(one.stamp(), other.stamp())?.cloned();
    let words = either(one.words(), other.words())?.cloned();
    match (stamp, words) {
        (Some(stamp), Some(words)) => Some(Says::Both { stamp, words }),
        (Some(stamp), None) => Some(Says::Stamp(stamp)),
        (None, Some(words)) => Some(Says::Words(words)),
        (None, None) => None,
    }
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
        Says::Stamp(_) | Says::Words(_) => Says::Stamp(stamp),
    }
}
