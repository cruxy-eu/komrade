//! What I write on the code of a change, between review and the wire.

use std::collections::BTreeSet;

use komrade_control_api::Actor;
use komrade_control_server::Reply;
use komrade_kernel::{Repository, RequestId};
use komrade_review::{
    BranchName, Caller, ChangeHead, ChangeId, ChangeThreads, Changed, Comment, CommentError,
    CommentId, CommitId, CommitRange, DraftAnswer, DraftError, DraftRequest, EndError, FileHash,
    FinishError, Given, NamedThread, OnThePlace, ReplyBy, ReplyWaits, ResolvedBy, ReviewId,
    ReviewedDiff, Says, Sending, SendingEnded, Sits, Stamp, StampKind, Stands, Suggestion,
    TakeError, Thread, ThreadId, ThreadNow, Verdict, Words,
};
use komrade_review_api as api;
use komrade_review_diff::{
    Anchor, AnchorParts, AnchoredLines, AtBase, Clue, Columns, FileSides, LineRange, Placed, Sided,
    Span, Stood,
};

/// The operations on what I write.
pub(crate) enum Operation {
    Add(api::AddComment),
    Change(api::ChangeComment),
    Delete(api::DeleteComment),
    Restore(api::RestoreComment),
    Reply(api::ReplyToThread, Caller),
    Resolve(api::ResolveThread, Caller),
    Reopen(api::ReopenThread),
    Take(api::TakeCommentsToSend),
    End(api::EndSending),
    Finish(api::FinishReview),
    AsText(api::ReviewAsText),
}

/// What an operation on what I write answers. Its JSON is that of the answer of the operation itself.
#[derive(Debug)]
pub(crate) enum Answer {
    Changed(Box<api::Changed>),
    Thread(Box<api::Thread>),
    Sending(api::Sending),
    Threads(Vec<api::Thread>),
    Finished(api::FinishedReview),
    AsText(api::WrittenText),
}

impl Answer {
    /// The reply to the operation that it answers.
    pub(crate) fn reply(answer: Result<Self, api::DraftError>) -> Reply {
        match answer {
            Ok(Self::Changed(changed)) => Reply::of::<api::AddComment>(Ok(*changed)),
            Ok(Self::Thread(thread)) => Reply::of::<api::DeleteComment>(Ok(*thread)),
            Ok(Self::Sending(sending)) => Reply::of::<api::TakeCommentsToSend>(Ok(sending)),
            Ok(Self::Threads(threads)) => Reply::of::<api::EndSending>(Ok(threads)),
            Ok(Self::Finished(review)) => Reply::of::<api::FinishReview>(Ok(review)),
            Ok(Self::AsText(text)) => Reply::of::<api::ReviewAsText>(Ok(text)),
            Err(error) => Reply::of::<api::AddComment>(Err(error)),
        }
    }
}

/// What `operation` asks review, and of which change.
pub(crate) fn asked(operation: Operation) -> Result<(ChangeId, DraftRequest), api::DraftError> {
    use Operation as Op;
    let on = |repository: Repository, branch: String| match BranchName::new(&branch) {
        Ok(branch) => Ok(ChangeId { repository, branch }),
        Err(_) => Err(api::DraftError::UnknownChange { repository, branch }),
    };
    Ok(match operation {
        Op::Add(it) => {
            let head = CommitId::new(&it.head);
            let head = head.map_err(|error| api::DraftError::NoPlace {
                reason: error.to_string(),
            })?;
            let add = DraftRequest::AddComment {
                path: it.path,
                place: read_place(it.place)?,
                head,
                says: read_says(it.says)?,
                saw: read_on_the_place(it.saw)?,
            };
            (on(it.repository, it.branch)?, add)
        }
        Op::Change(it) => {
            let comment = CommentId(it.comment);
            let says = read_says(it.says)?;
            let saw = read_says(it.saw)?;
            let change = DraftRequest::ChangeComment { comment, says, saw };
            (on(it.repository, it.branch)?, change)
        }
        Op::Delete(it) => {
            let comment = CommentId(it.comment);
            let saw = read_says(it.saw)?;
            let delete = DraftRequest::DeleteComment { comment, saw };
            (on(it.repository, it.branch)?, delete)
        }
        Op::Restore(it) => {
            let thread = Box::new(read_thread(*it.thread)?);
            let saw = read_on_the_place(it.saw)?;
            let restore = DraftRequest::RestoreComment { thread, saw };
            (on(it.repository, it.branch)?, restore)
        }
        Op::Reply(it, by) => {
            let reply = DraftRequest::Reply {
                thread: named(it.named),
                by,
                words: read_words(it.words)?,
            };
            (on(it.repository, it.branch)?, reply)
        }
        Op::Resolve(it, by) => {
            let thread = named(it.named);
            let resolve = DraftRequest::ResolveThread { thread, by };
            (on(it.repository, it.branch)?, resolve)
        }
        Op::Reopen(it) => {
            let thread = ThreadId(it.thread);
            let saw = read_on_the_place(it.saw)?;
            let again = DraftRequest::AskAgain { thread, saw };
            (on(it.repository, it.branch)?, again)
        }
        Op::Take(it) => {
            let take = DraftRequest::TakeCommentsToSend {
                request: request(&it.request)?,
                to: it.address,
            };
            (on(it.repository, it.branch)?, take)
        }
        Op::Finish(it) => {
            let commit = |commit: &str| {
                CommitId::new(commit).map_err(|error| api::DraftError::NoPlace {
                    reason: error.to_string(),
                })
            };
            let finish = DraftRequest::Finish {
                request: request(&it.request)?,
                verdict: match it.verdict {
                    api::Verdict::Comment => Verdict::Comment,
                    api::Verdict::Approve => Verdict::Approve,
                    api::Verdict::RequestChanges => Verdict::RequestChanges,
                },
                on: CommitRange {
                    base: commit(&it.base)?,
                    head: commit(&it.head)?,
                },
                words: it.words.map(read_words).transpose()?,
            };
            (on(it.repository, it.branch)?, finish)
        }
        Op::AsText(it) => {
            let review = it.review.map(ReviewId);
            let read = DraftRequest::ReadAsText { review };
            (on(it.repository, it.branch)?, read)
        }
        Op::End(it) => {
            let end = DraftRequest::EndSending {
                request: request(&it.request)?,
                how: match it.ended {
                    api::SendingEnded::Sent { message } => SendingEnded::Sent { message },
                    api::SendingEnded::Refused => SendingEnded::Refused,
                },
            };
            (on(it.repository, it.branch)?, end)
        }
    })
}

fn named(thread: api::NamedThread) -> NamedThread {
    match thread {
        api::NamedThread::Thread(thread) => NamedThread::Thread(ThreadId(thread)),
        api::NamedThread::Comment(comment) => NamedThread::OfComment(CommentId(comment)),
    }
}

/// How a comment of mine stands, and the reply of mine in its thread that was not sent.
pub(crate) type Stand = (Stands, Option<ReplyWaits>);

pub(crate) fn caller(actor: Actor) -> Caller {
    match actor {
        Actor::Me => Caller::Me,
        Actor::Session { id, address } => Caller::Session { id, address },
    }
}

fn request(id: &str) -> Result<RequestId, api::DraftError> {
    RequestId::new(id).map_err(|_| api::DraftError::InvalidRequest)
}

/// The answer to a client, whose comments stand as `stands` says.
pub(crate) fn answer(
    answer: Result<DraftAnswer, DraftError>,
    stands: impl Fn(&Thread) -> Stand,
) -> Result<Answer, api::DraftError> {
    let thread = |it: &Thread| self::thread(it, stands(it));
    Ok(match answer.map_err(error)? {
        DraftAnswer::Changed(changed) => {
            let Changed {
                thread: now,
                before,
            } = *changed;
            Answer::Changed(Box::new(api::Changed {
                thread: thread(&now),
                before: before.as_ref().map(thread),
            }))
        }
        DraftAnswer::Deleted(gone) => Answer::Thread(Box::new(thread(&gone))),
        DraftAnswer::Resolved(resolved) => Answer::Thread(Box::new(thread(&resolved))),
        DraftAnswer::Taken { sending, left } => Answer::Sending(self::sending(sending, left)),
        DraftAnswer::Ended(threads) => Answer::Threads(threads.iter().map(thread).collect()),
        DraftAnswer::Finished(review) => Answer::Finished(api::FinishedReview {
            review: review.id.0,
            verdict: crate::wire::verdict(review.verdict),
            head: review.on.head.to_string(),
            at: review.finished_at,
            diff: match review.diff {
                ReviewedDiff::Kept(_) => api::ReviewedDiff::Kept,
                ReviewedDiff::TooLarge { most_bytes } => api::ReviewedDiff::TooLarge {
                    most_bytes: bytes(most_bytes),
                },
            },
        }),
        DraftAnswer::AsText(text) => Answer::AsText(api::WrittenText::new(text.as_str())),
    })
}

fn sending(sending: Sending, left: usize) -> api::Sending {
    api::Sending {
        request: sending.request.to_string(),
        address: sending.to,
        text: api::WrittenText::new(sending.text),
        comments: sending.comments.into_iter().map(|it| it.0).collect(),
        left: u32::try_from(left).unwrap_or(u32::MAX),
    }
}

fn error(error: DraftError) -> api::DraftError {
    match error {
        DraftError::UnknownChange { change } => api::DraftError::UnknownChange {
            repository: change.repository,
            branch: change.branch.to_string(),
        },
        DraftError::NotLoaded { .. } => api::DraftError::NotRead,
        DraftError::NotSaved { .. } | DraftError::DiffNotSaved => api::DraftError::NotSaved,
        DraftError::NotFinished { error } => match error {
            FinishError::SaysNothing => api::DraftError::SaysNothing,
            FinishError::RequestUsed { request } => api::DraftError::RequestUsed {
                request: request.to_string(),
            },
        },
        DraftError::DiffNotRead { head, .. } => api::DraftError::DiffNotRead {
            head: head.to_string(),
        },
        DraftError::NoFiles { .. } => api::DraftError::NoFiles,
        DraftError::AnotherHead { head, now } => api::DraftError::AnotherHead {
            head: head.to_string(),
            now: now.to_string(),
        },
        DraftError::OtherHead { head, now } => api::DraftError::OtherHead {
            head: head.to_string(),
            now: now.to_string(),
        },
        DraftError::NoSuchFile { path } => api::DraftError::NoSuchFile { path },
        DraftError::FileNotRead { path } => api::DraftError::FileNotRead { path },
        DraftError::NoPlace { error } => no_place(error),
        DraftError::Comment { error } => comment_error(error),
        DraftError::NotTaken { error } => match error {
            TakeError::NothingToSend => api::DraftError::NothingToSend,
            TakeError::OnlyKeep => api::DraftError::OnlyKeep,
            TakeError::TooLong { most, given } => api::DraftError::TooLong {
                most: bytes(most),
                given: bytes(given),
            },
            TakeError::NotPlaced { comment } => api::DraftError::NotPlaced { comment: comment.0 },
            TakeError::RequestUsed { request } => api::DraftError::RequestUsed {
                request: request.to_string(),
            },
        },
        DraftError::NoSuchReview { review } => api::DraftError::NoSuchReview { review: review.0 },
        DraftError::NothingWritten => api::DraftError::NothingWritten,
        DraftError::NotEnded { error } => match error {
            EndError::NoSuchRequest { request } => api::DraftError::NoSuchRequest {
                request: request.to_string(),
            },
            EndError::EndedOtherwise { request } => api::DraftError::EndedOtherwise {
                request: request.to_string(),
            },
        },
    }
}

fn comment_error(error: CommentError) -> api::DraftError {
    match error {
        CommentError::NoSuggestionThere => no_place(CommentError::NoSuggestionThere),
        CommentError::CommentGone { comment } => {
            api::DraftError::CommentGone { comment: comment.0 }
        }
        CommentError::NoSuchComment { comment } => {
            api::DraftError::NoSuchComment { comment: comment.0 }
        }
        CommentError::NoSuchThread { thread } => api::DraftError::NoSuchThread { thread: thread.0 },
        CommentError::OnItsWay { comment } => api::DraftError::OnItsWay { comment: comment.0 },
        CommentError::IsFinished { comment } => api::DraftError::IsFinished { comment: comment.0 },
        CommentError::WasSent { comment } => api::DraftError::WasSent { comment: comment.0 },
        CommentError::NotSent { comment } => api::DraftError::NotSent { comment: comment.0 },
        CommentError::SentToAnother { comment } => {
            api::DraftError::SentToAnother { comment: comment.0 }
        }
        CommentError::NotResolved { comment } => {
            api::DraftError::NotResolved { comment: comment.0 }
        }
        CommentError::IsResolved { comment } => api::DraftError::IsResolved { comment: comment.0 },
        CommentError::IsAReply { comment } => api::DraftError::IsAReply { comment: comment.0 },
        CommentError::ReplyWaits { comment } => api::DraftError::ReplyWaits { comment: comment.0 },
        CommentError::ReplyOnItsWay { comment } => {
            api::DraftError::ReplyOnItsWay { comment: comment.0 }
        }
        CommentError::AnswersFull { most } => api::DraftError::AnswersFull {
            most: u32::try_from(most).unwrap_or(u32::MAX),
        },
        CommentError::TooManyReplies { comment, most } => api::DraftError::TooManyReplies {
            comment: comment.0,
            most: u32::try_from(most).unwrap_or(u32::MAX),
        },
        CommentError::NeverWent { comment } => api::DraftError::NeverWent { comment: comment.0 },
        CommentError::SaysAnother { comment } => {
            api::DraftError::SaysAnother { comment: comment.0 }
        }
        CommentError::NotPlaced { comment } => api::DraftError::NotPlaced { comment: comment.0 },
    }
}

fn bytes(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn no_place(reason: impl ToString) -> api::DraftError {
    api::DraftError::NoPlace {
        reason: reason.to_string(),
    }
}

pub(crate) fn threads(threads: &ChangeThreads) -> api::Threads {
    match threads {
        ChangeThreads::Loading => api::Threads::Loading,
        ChangeThreads::NotRead => api::Threads::NotRead,
        ChangeThreads::Ready(threads) => api::Threads::Ready {
            threads: threads.iter().map(thread_now).collect(),
        },
    }
}

fn thread_now(now: &ThreadNow) -> api::ThreadNow {
    let sits = match &now.sits {
        None => api::Sits::NotKnown,
        Some(Sits { path, placed, .. }) => {
            let path = path.clone();
            match placed {
                Placed::At(at) => api::Sits::At {
                    path,
                    place: place(*at),
                },
                Placed::Outdated => api::Sits::Outdated { path },
                Placed::Gone => api::Sits::Gone { path },
            }
        }
    };
    api::ThreadNow {
        thread: thread(&now.thread, (now.stands, now.reply_waits)),
        sits,
    }
}

fn thread(thread: &Thread, (stands, waits): Stand) -> api::Thread {
    let message = || {
        let sent = thread.comment.sent.as_ref();
        sent.and_then(|sent| sent.message.clone())
    };
    let stands = match (stands, &thread.resolved) {
        (Stands::Resolved, Some(resolved)) => api::Stands::Resolved {
            by: match &resolved.by {
                ResolvedBy::Me => api::ResolvedBy::Me,
                ResolvedBy::Session(session) => api::ResolvedBy::Session(session.clone()),
                ResolvedBy::Itself => api::ResolvedBy::Itself,
            },
            at: resolved.at,
            message: message(),
        },
        (Stands::Sent | Stands::Resolved, _) => api::Stands::Sent { message: message() },
        (Stands::OnItsWay, _) => api::Stands::OnItsWay,
        (Stands::NotSent, _) => api::Stands::NotSent,
    };
    let says = &thread.comment.says;
    api::Thread {
        id: thread.id.0,
        comment: api::Comment {
            number: thread.comment.id.0,
            stamp: says.stamp().map(|stamp| api::Stamp {
                kind: stamp_kind(stamp.kind),
                sentence: stamp.sentence.clone(),
            }),
            words: says.words().map(words),
            suggestion: says
                .suggestion()
                .map(|it| api::CodeLines(it.lines().to_vec())),
            at: thread.comment.written_at,
        },
        replies: thread.replies.iter().map(|it| reply(it, waits)).collect(),
        again: thread.again.map(|again| again.0),
        stands,
        written: written(thread),
    }
}

fn words(words: &Words) -> api::Words {
    api::Words {
        text: api::WrittenText::new(words.as_str()),
        given: match words.given() {
            Given::Typed => api::Given::Typed,
            Given::Spoken => api::Given::Spoken,
        },
    }
}

/// `waits` is of the one of mine that was not sent.
fn reply(reply: &komrade_review::Reply, waits: Option<ReplyWaits>) -> api::Reply {
    let by = match &reply.by {
        ReplyBy::Session(session) => api::ReplyBy::Session {
            session: session.clone(),
        },
        ReplyBy::Me { sent } => api::ReplyBy::Me(match (sent, waits) {
            (Some(sent), _) => api::ReplyStands::Sent {
                message: sent.message.clone(),
            },
            (None, Some(ReplyWaits::OnItsWay)) => api::ReplyStands::OnItsWay,
            (None, Some(ReplyWaits::NotSent) | None) => api::ReplyStands::NotSent,
        }),
    };
    api::Reply {
        number: reply.id.0,
        by,
        words: words(&reply.words),
        at: reply.written_at,
    }
}

fn written(thread: &Thread) -> api::Written {
    let parts = thread.anchor.parts();
    let hash = |hash: Option<FileHash>| hash.map(|it| it.to_string()).unwrap_or_default();
    let of_old = |lines| written_lines(lines, hash(thread.written_in.old));
    let of_new = |lines| written_lines(lines, hash(thread.written_in.new));
    let (old, new) = match &parts.on {
        Sided::Old(old) => (Some(of_old(old)), None),
        Sided::New(new) => (None, Some(of_new(new))),
        Sided::Both { old, new } => (Some(of_old(old)), Some(of_new(new))),
    };
    api::Written {
        head: thread.written_on.head.to_string(),
        of_head: match thread.of_head {
            ChangeHead::Pushed => api::ChangeHead::Pushed,
            ChangeHead::Local => api::ChangeHead::Local,
        },
        base: thread.written_on.base.to_string(),
        path: parts.path.clone(),
        at_base: match &parts.at_base {
            AtBase::SamePath => api::AtBase::SamePath,
            AtBase::RenamedFrom(from) => api::AtBase::RenamedFrom(from.clone()),
            AtBase::Nothing => api::AtBase::Nothing,
        },
        old,
        new,
    }
}

fn written_lines(lines: &AnchoredLines, file: String) -> api::WrittenLines {
    api::WrittenLines {
        span: api::Span {
            start: lines.first,
            count: u32::try_from(lines.text.len()).unwrap_or(u32::MAX),
            columns: lines.columns.map(columns),
        },
        text: api::CodeLines(lines.text.clone()),
        before: api::CodeLines(lines.before.clone()),
        after: api::CodeLines(lines.after.clone()),
        clues: lines.clues.iter().copied().map(clue).collect(),
        before_stood: lines.stood.before,
        after_stood: lines.stood.after,
        file,
    }
}

fn clue(clue: Clue) -> api::Clue {
    match clue {
        Clue::Once => api::Clue::Once,
        Clue::Place => api::Clue::Place,
        Clue::Apart => api::Clue::Apart,
    }
}

fn read_clue(clue: api::Clue) -> Clue {
    match clue {
        api::Clue::Once => Clue::Once,
        api::Clue::Place => Clue::Place,
        api::Clue::Apart => Clue::Apart,
    }
}

fn place(place: Sided<Span>) -> api::Place {
    let (old, new) = match place {
        Sided::Old(old) => (Some(span(old)), None),
        Sided::New(new) => (None, Some(span(new))),
        Sided::Both { old, new } => (Some(span(old)), Some(span(new))),
    };
    api::Place { old, new }
}

fn span(span: Span) -> api::Span {
    api::Span {
        start: span.lines.start,
        count: span.lines.count,
        columns: span.columns.map(columns),
    }
}

fn columns(columns: Columns) -> api::Columns {
    api::Columns {
        first: columns.first,
        last: columns.last,
    }
}

fn read_columns(columns: api::Columns) -> Columns {
    Columns {
        first: columns.first,
        last: columns.last,
    }
}

fn sided<T>(old: Option<T>, new: Option<T>) -> Result<Sided<T>, api::DraftError> {
    match (old, new) {
        (Some(old), Some(new)) => Ok(Sided::Both { old, new }),
        (Some(old), None) => Ok(Sided::Old(old)),
        (None, Some(new)) => Ok(Sided::New(new)),
        (None, None) => Err(no_place("it is on no line")),
    }
}

fn read_place(place: api::Place) -> Result<Sided<Span>, api::DraftError> {
    let span = |span: api::Span| Span {
        lines: LineRange {
            start: span.start,
            count: span.count,
        },
        columns: span.columns.map(read_columns),
    };
    sided(place.old.map(span), place.new.map(span))
}

fn read_words(words: api::Words) -> Result<Words, api::DraftError> {
    let given = match words.given {
        api::Given::Typed => Given::Typed,
        api::Given::Spoken => Given::Spoken,
    };
    let read = Words::new(words.text.as_str(), given);
    read.map_err(|error| api::DraftError::InvalidComment {
        reason: error.to_string(),
    })
}

fn says(
    stamp: Option<Stamp>,
    words: Option<api::Words>,
    suggestion: Option<api::CodeLines>,
) -> Result<Says, api::DraftError> {
    let suggestion = suggestion.map(|lines| Suggestion::new(&lines.0));
    let suggestion = suggestion.transpose().map_err(invalid)?;
    Says::of(stamp, words.map(read_words).transpose()?, suggestion).map_err(invalid)
}

fn invalid(reason: impl ToString) -> api::DraftError {
    api::DraftError::InvalidComment {
        reason: reason.to_string(),
    }
}

fn read_says(given: api::Says) -> Result<Says, api::DraftError> {
    let stamp = given.stamp.map(read_stamp_kind).transpose()?;
    says(stamp.map(Stamp::from), given.words, given.suggestion)
}

fn read_on_the_place(saw: api::OnThePlace) -> Result<OnThePlace, api::DraftError> {
    Ok(match saw {
        api::OnThePlace::Nothing => OnThePlace::Nothing,
        api::OnThePlace::Comment { comment, says } => OnThePlace::Comment {
            comment: CommentId(comment),
            says: read_says(says)?,
        },
    })
}

/// The thread that a client hands back, as it was when it went. One that was sent never went, nor one with replies.
fn read_thread(thread: api::Thread) -> Result<Thread, api::DraftError> {
    let comment = thread.comment;
    if thread.stands != api::Stands::NotSent || !thread.replies.is_empty() {
        return Err(api::DraftError::NeverWent {
            comment: comment.number,
        });
    }
    let stamp = comment.stamp.map(|stamp| {
        let read = Stamp::with_sentence(read_stamp_kind(stamp.kind)?, stamp.sentence);
        read.map_err(|error| api::DraftError::InvalidComment {
            reason: error.to_string(),
        })
    });
    let stamp = stamp.transpose()?;
    let written = thread.written;
    let commit = |id: &str| CommitId::new(id).map_err(no_place);
    let hash = |lines: &Option<api::WrittenLines>| {
        let hash = lines.as_ref().map(|lines| lines.file.parse::<FileHash>());
        hash.transpose().map_err(no_place)
    };
    let written_in = FileSides {
        old: hash(&written.old)?,
        new: hash(&written.new)?,
    };
    let on = sided(
        written.old.map(read_written_lines),
        written.new.map(read_written_lines),
    )?;
    let anchor = Anchor::from_parts(AnchorParts {
        path: written.path,
        at_base: match written.at_base {
            api::AtBase::SamePath => AtBase::SamePath,
            api::AtBase::RenamedFrom(from) => AtBase::RenamedFrom(from),
            api::AtBase::Nothing => AtBase::Nothing,
        },
        on,
    });
    Ok(Thread {
        id: ThreadId(thread.id),
        anchor: anchor.map_err(no_place)?,
        written_on: CommitRange {
            base: commit(&written.base)?,
            head: commit(&written.head)?,
        },
        of_head: match written.of_head {
            api::ChangeHead::Pushed => ChangeHead::Pushed,
            api::ChangeHead::Local => ChangeHead::Local,
        },
        written_in,
        comment: Comment {
            id: CommentId(comment.number),
            says: says(stamp, comment.words, comment.suggestion)?,
            written_at: comment.at,
            sent: None,
        },
        replies: Vec::new(),
        again: thread.again.map(CommentId),
        resolved: None,
    })
}

fn read_written_lines(lines: api::WrittenLines) -> AnchoredLines {
    AnchoredLines {
        first: lines.span.start,
        columns: lines.span.columns.map(read_columns),
        text: lines.text.0,
        before: lines.before.0,
        after: lines.after.0,
        clues: lines
            .clues
            .into_iter()
            .map(read_clue)
            .collect::<BTreeSet<_>>(),
        stood: Stood {
            before: lines.before_stood,
            after: lines.after_stood,
        },
    }
}

fn stamp_kind(kind: StampKind) -> api::StampKind {
    match kind {
        StampKind::Delete => api::StampKind::Delete,
        StampKind::PutBack => api::StampKind::PutBack,
        StampKind::Move => api::StampKind::Move,
        StampKind::Bad => api::StampKind::Bad,
        StampKind::Overdone => api::StampKind::Overdone,
        StampKind::Rename => api::StampKind::Rename,
        StampKind::Test => api::StampKind::Test,
        StampKind::Why => api::StampKind::Why,
        StampKind::ProveIt => api::StampKind::ProveIt,
        StampKind::Keep => api::StampKind::Keep,
    }
}

fn read_stamp_kind(kind: api::StampKind) -> Result<StampKind, api::DraftError> {
    Ok(match kind {
        api::StampKind::Delete => StampKind::Delete,
        api::StampKind::PutBack => StampKind::PutBack,
        api::StampKind::Move => StampKind::Move,
        api::StampKind::Bad => StampKind::Bad,
        api::StampKind::Overdone => StampKind::Overdone,
        api::StampKind::Rename => StampKind::Rename,
        api::StampKind::Test => StampKind::Test,
        api::StampKind::Why => StampKind::Why,
        api::StampKind::ProveIt => StampKind::ProveIt,
        api::StampKind::Keep => StampKind::Keep,
        api::StampKind::Unknown => {
            return Err(api::DraftError::InvalidComment {
                reason: "review knows no such stamp".to_owned(),
            });
        }
    })
}
