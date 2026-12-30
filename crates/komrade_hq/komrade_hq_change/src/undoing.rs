//! What I set on a change, as steps that the window can take back and set again.
//!
//! What puts a step back comes from the answer of review alone. An undo and a redo go through the queue that the step went
//! through, so review hears all of it in the order in which I pressed the keys.

use std::collections::BTreeSet;

use komrade_hq_shell::{ChangeRef, Goes, History, Step, StepId, StepOutcome};
use komrade_kernel::Repository;
use komrade_review_api::{
    ChangeComment, Changed, DeleteComment, DraftError, MarkError, MarkMoves, MarkRead, MarkSeen,
    MarkSeenError, MarkUnread, MarkViewed, MarkViewedError, OnThePlace, RestoreComment, Says,
    SeenMark, Thread, UnmarkSeen, UnmarkViewed, ViewState, WrittenText,
};

use crate::drafting::{NotWritten, Write, Wrote};
use crate::marking::{ChangeMark, NotMarked};

/// What an undo or a redo asks of review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operation {
    Mark(Box<Marks>),
    Change(ChangeComment),
    Delete(DeleteComment),
    Restore(RestoreComment),
}

/// What one gesture marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marks {
    pub mark: ChangeMark,
    /// Set after it, once review has that one.
    pub then: Option<ChangeMark>,
}

/// What became of the steps of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepNews {
    /// I did something that may set something. What it became follows, always.
    Began(StepId),
    /// It set this, or nothing.
    Became {
        step: StepId,
        what: Option<Box<Step<Operation>>>,
    },
    /// What came of taking it back or setting it again.
    Came {
        step: StepId,
        outcome: Box<StepOutcome<Operation>>,
    },
    /// These comments of `change` are on their way to an agent.
    Sent {
        change: ChangeRef,
        comments: Vec<u32>,
    },
}

impl StepNews {
    pub fn tell(self, history: &mut History<Operation>) {
        match self {
            Self::Began(step) => history.began(step),
            Self::Became { step, what } => history.became(step, what.map(|it| *it)),
            Self::Came { step, outcome } => history.came(step, *outcome),
            Self::Sent { change, comments } => {
                let mut sent: BTreeSet<u32> = comments.into_iter().collect();
                history.drop_steps(|step| {
                    let both = [&step.sets, &step.puts_back];
                    let numbers = both.into_iter().filter_map(Operation::comment);
                    let numbers: Vec<u32> = numbers.collect();
                    let goes = step.sets.change() == change
                        && numbers.iter().any(|number| sent.contains(number));
                    // What one of them replaced can only come back in its place.
                    if goes {
                        sent.extend(numbers);
                    }
                    goes
                });
            }
        }
    }
}

/// What was there before a mark was set or taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkWas {
    Seen(Option<SeenMark>),
    /// The head that I had read it up to.
    Read {
        was: Option<String>,
        /// Where it is now: the same when it stayed.
        is: Option<String>,
    },
    Viewed(ViewState),
}

impl Operation {
    pub fn change(&self) -> ChangeRef {
        let (repository, branch) = match self {
            Self::Mark(marks) => return marks.mark.change(),
            Self::Change(it) => (&it.repository, &it.branch),
            Self::Delete(it) => (&it.repository, &it.branch),
            Self::Restore(it) => (&it.repository, &it.branch),
        };
        ChangeRef {
            repository: repository.clone(),
            branch: branch.clone(),
        }
    }

    /// What review is asked to write for it, when it is no mark.
    pub(crate) fn writes(self) -> Option<Write> {
        match self {
            Self::Mark(_) => None,
            Self::Change(it) => Some(Write::Change(it)),
            Self::Delete(it) => Some(Write::Delete(it)),
            Self::Restore(it) => Some(Write::Restore(it)),
        }
    }

    /// The number of the comment that it is about.
    pub fn comment(&self) -> Option<u32> {
        match self {
            Self::Mark(_) => None,
            Self::Change(it) => Some(it.comment),
            Self::Delete(it) => Some(it.comment),
            Self::Restore(it) => Some(it.thread.comment.number),
        }
    }

    /// The thread that it puts back.
    pub(crate) fn thread(&self) -> Option<&Thread> {
        match self {
            Self::Restore(it) => Some(&it.thread),
            Self::Mark(_) | Self::Change(_) | Self::Delete(_) => None,
        }
    }

    /// What I wrote that it holds.
    pub fn words(&self) -> Option<&WrittenText> {
        let words = match self {
            Self::Mark(_) | Self::Delete(_) => None,
            Self::Change(it) => it.says.words.as_ref(),
            Self::Restore(it) => it.thread.comment.words.as_ref(),
        };
        words.map(|it| &it.text)
    }
}

/// The step that setting or taking back `mark` was, when `was` was there before. `viewed` marks the file again whose viewed
/// mark it took back, as it was on the screen. None when nothing changed.
pub(crate) fn step_of_mark(
    mark: &ChangeMark,
    was: &MarkWas,
    viewed: Option<MarkViewed>,
) -> Option<Step<ChangeMark>> {
    let puts_back = match (mark, was) {
        (ChangeMark::Seen(_) | ChangeMark::NotSeen(_), MarkWas::Seen(was)) => {
            seen_before(mark, was.as_ref())?
        }
        (ChangeMark::Read(_) | ChangeMark::NotRead(_), MarkWas::Read { was, is }) if was != is => {
            read_before(mark, was.clone(), is.clone())
        }
        (ChangeMark::Viewed(it), MarkWas::Viewed(ViewState::NotViewed)) => {
            ChangeMark::NotViewed(UnmarkViewed {
                repository: it.repository.clone(),
                branch: it.branch.clone(),
                path: it.path.clone(),
            })
        }
        (ChangeMark::NotViewed(_), MarkWas::Viewed(ViewState::Viewed)) => {
            ChangeMark::Viewed(viewed?)
        }
        (ChangeMark::Viewed(_), MarkWas::Viewed(ViewState::Viewed))
        | (ChangeMark::NotViewed(_), MarkWas::Viewed(ViewState::NotViewed))
        | (ChangeMark::Read(_) | ChangeMark::NotRead(_), _)
        | (
            ChangeMark::Seen(_) | ChangeMark::NotSeen(_),
            MarkWas::Viewed(_) | MarkWas::Read { .. },
        )
        | (
            ChangeMark::Viewed(_) | ChangeMark::NotViewed(_),
            MarkWas::Seen(_) | MarkWas::Read { .. },
        ) => return None,
    };
    Some(Step {
        sets: mark.clone(),
        puts_back,
    })
}

/// The step of a gesture whose marks were these. None when neither changed something.
pub(crate) fn step_of_marks(
    first: Option<Step<ChangeMark>>,
    then: Option<Step<ChangeMark>>,
) -> Option<Step<Marks>> {
    let both = [first, then].map(|half| half.map(|it| (it.sets, it.puts_back)).unzip());
    let [(first_sets, first_back), (then_sets, then_back)] = both;
    Some(Step {
        sets: Marks::of([first_sets, then_sets])?,
        puts_back: Marks::of([first_back, then_back])?,
    })
}

impl Marks {
    fn of(marks: [Option<ChangeMark>; 2]) -> Option<Self> {
        let mut marks = marks.into_iter().flatten();
        Some(Self {
            mark: marks.next()?,
            then: marks.next(),
        })
    }
}

/// What puts the read mark `was` back that `mark` moved to `is`. An undo goes back to it only while the mark is still there,
/// and a redo only forward, as the press did: I may have read more since.
fn read_before(mark: &ChangeMark, was: Option<String>, is: Option<String>) -> ChangeMark {
    let ChangeRef { repository, branch } = mark.change();
    let Some(head) = was else {
        return ChangeMark::NotRead(MarkUnread {
            repository,
            branch,
            from: is,
        });
    };
    let moves = match (mark, is) {
        (
            ChangeMark::Read(MarkRead {
                moves: MarkMoves::Forward,
                ..
            }),
            Some(is),
        ) => MarkMoves::From(is),
        (
            ChangeMark::Read(_)
            | ChangeMark::NotRead(_)
            | ChangeMark::Seen(_)
            | ChangeMark::NotSeen(_)
            | ChangeMark::Viewed(_)
            | ChangeMark::NotViewed(_),
            _,
        ) => MarkMoves::Forward,
    };
    ChangeMark::Read(MarkRead {
        repository,
        branch,
        head,
        moves,
    })
}

/// What puts the seen mark `was` back that `mark` replaced. None when it is the same.
fn seen_before(mark: &ChangeMark, was: Option<&SeenMark>) -> Option<ChangeMark> {
    let is = match mark {
        ChangeMark::Seen(it) => Some((&it.head, &it.base)),
        ChangeMark::NotSeen(_)
        | ChangeMark::Read(_)
        | ChangeMark::NotRead(_)
        | ChangeMark::Viewed(_)
        | ChangeMark::NotViewed(_) => None,
    };
    if is == was.map(|it| (&it.head, &it.base)) {
        return None;
    }
    let ChangeRef { repository, branch } = mark.change();
    Some(match was.cloned() {
        Some(SeenMark { head, base }) => ChangeMark::Seen(MarkSeen {
            repository,
            branch,
            head,
            base,
        }),
        None => ChangeMark::NotSeen(UnmarkSeen { repository, branch }),
    })
}

/// The step that `wrote` was on `change`. None when nothing changed, or when it is nothing to take back: what an agent has,
/// and what is resolved.
pub(crate) fn step_of(change: &ChangeRef, wrote: &Wrote) -> Option<Step<Operation>> {
    let ChangeRef { repository, branch } = change;
    // Each names what the other one leaves, so it touches nothing that another window wrote there since.
    let restore = |thread: &Thread, saw: OnThePlace| {
        Operation::Restore(RestoreComment {
            repository: repository.clone(),
            branch: branch.clone(),
            thread: Box::new(thread.clone()),
            saw: Some(saw),
        })
    };
    let delete = |thread: &Thread| {
        Operation::Delete(DeleteComment {
            repository: repository.clone(),
            branch: branch.clone(),
            comment: thread.comment.number,
            saw: Some(said(thread)),
        })
    };
    let says = |thread: &Thread, saw: &Thread| {
        Operation::Change(ChangeComment {
            repository: repository.clone(),
            branch: branch.clone(),
            comment: thread.comment.number,
            says: said(thread),
            saw: Some(said(saw)),
        })
    };
    let (sets, puts_back) = match wrote {
        Wrote::Changed(changed) => {
            let Changed { thread, before } = &**changed;
            match before {
                Some(before) if before == thread => return None,
                Some(before) if before.id == thread.id => {
                    (says(thread, before), says(before, thread))
                }
                Some(before) => (
                    restore(thread, there(before)),
                    restore(before, there(thread)),
                ),
                // Set again it keeps its number.
                None => (restore(thread, OnThePlace::Nothing), delete(thread)),
            }
        }
        Wrote::Deleted(gone) => (delete(gone), restore(gone, OnThePlace::Nothing)),
        Wrote::Resolved(_) | Wrote::Taken { .. } | Wrote::Mailed(_) | Wrote::Ended(_) => {
            return None;
        }
    };
    Some(Step { sets, puts_back })
}

/// What the comment of `thread` says.
pub(crate) fn said(thread: &Thread) -> Says {
    let comment = &thread.comment;
    Says {
        stamp: comment.stamp.as_ref().map(|stamp| stamp.kind),
        words: comment.words.clone(),
        suggestion: comment.suggestion.clone(),
    }
}

/// `thread`, as what is on its place.
pub(crate) fn there(thread: &Thread) -> OnThePlace {
    OnThePlace::Comment {
        comment: thread.comment.number,
        says: said(thread),
    }
}

/// What came of an undo or a redo on `change` that review answered with `answer`.
pub(crate) fn came_of_writing(
    change: &ChangeRef,
    history: ForHistory,
    answer: &Result<Wrote, NotWritten>,
    refusals: &Refusals,
) -> StepOutcome<Operation> {
    match answer {
        Ok(wrote) => StepOutcome::Done {
            before: step_of(change, wrote).map(|step| step.puts_back),
        },
        Err(why) => refusals.of_writing(history, why).outcome(),
    }
}

/// How long something stands in the way of an undo or a redo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InTheWay {
    /// The same may be done a little later.
    ForNow,
    ForGood,
}

/// What decides whether a refusal passes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Refusals {
    /// The changes that left the inbox. Review may not know one that is not among them yet, as right after its start.
    gone: BTreeSet<ChangeRef>,
    /// The undo or the redo that was refused last, and why, while no other one was asked for since.
    last: Option<(ForHistory, Refusal)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Refusal {
    Writing(NotWritten),
    Marking(NotMarked),
}

impl Refusals {
    pub(crate) fn left(&mut self, changes: Vec<ChangeRef>) {
        self.gone.extend(changes);
    }

    pub(crate) fn is_there(&mut self, change: &ChangeRef) {
        self.gone.remove(change);
    }

    pub(crate) fn of_writing(&self, history: ForHistory, why: &NotWritten) -> InTheWay {
        let refusal = || Refusal::Writing(why.clone());
        self.unless_said_before(InTheWay::of_writing(why, self), history, refusal)
    }

    pub(crate) fn of_marking(&self, history: ForHistory, why: &NotMarked) -> InTheWay {
        let refusal = || Refusal::Marking(why.clone());
        self.unless_said_before(InTheWay::of_marking(why, self), history, refusal)
    }

    /// What should pass and is said twice in a row may never do so, and would hold up every step before this one.
    fn unless_said_before(
        &self,
        stands: InTheWay,
        history: ForHistory,
        refusal: impl FnOnce() -> Refusal,
    ) -> InTheWay {
        match (stands, &self.last) {
            (InTheWay::ForNow, Some((of, why))) if *of == history && *why == refusal() => {
                InTheWay::ForGood
            }
            (stands, _) => stands,
        }
    }

    /// Review answered what `history` asked it to write. [`of_writing`](Self::of_writing) is asked before this is told.
    pub(crate) fn wrote(&mut self, history: ForHistory, answer: Result<(), &NotWritten>) {
        self.answered(
            history,
            answer.map_err(|why| match why {
                // One that is on its way comes back or is sent, both soon.
                NotWritten::Refused(
                    DraftError::OnItsWay { .. } | DraftError::ReplyOnItsWay { .. },
                )
                | NotWritten::NotAnswered { .. } => None,
                NotWritten::Refused(_) => Some(Refusal::Writing(why.clone())),
            }),
        );
    }

    /// The same of a mark, with [`of_marking`](Self::of_marking).
    pub(crate) fn marked(&mut self, history: ForHistory, answer: Result<(), &NotMarked>) {
        self.answered(
            history,
            answer.map_err(|why| match why {
                NotMarked::NotAnswered { .. } => None,
                NotMarked::NotSeen(_)
                | NotMarked::NotUnseen(_)
                | NotMarked::NotRead(_)
                | NotMarked::NotUnread(_)
                | NotMarked::NotViewed(_) => Some(Refusal::Marking(why.clone())),
            }),
        );
    }

    fn answered(&mut self, history: ForHistory, answer: Result<(), Option<Refusal>>) {
        match answer {
            Err(refusal) => self.last = refusal.map(|refusal| (history, refusal)),
            // One of its two marks may be set each time, and the other one refused.
            Ok(()) => self.last = self.last.take().filter(|(of, _)| *of == history),
        }
    }

    /// Review says that it knows no such change.
    fn unknown(&self, repository: &Repository, branch: &str) -> InTheWay {
        let is_it = |it: &ChangeRef| it.repository == *repository && it.branch == branch;
        match self.gone.iter().any(is_it) {
            true => InTheWay::ForGood,
            false => InTheWay::ForNow,
        }
    }
}

impl InTheWay {
    fn of_writing(why: &NotWritten, refusals: &Refusals) -> Self {
        let NotWritten::Refused(error) = why else {
            return InTheWay::ForNow;
        };
        match error {
            DraftError::UnknownChange { repository, branch } => {
                refusals.unknown(repository, branch)
            }
            DraftError::NotRead
            | DraftError::NotSaved
            | DraftError::NoFiles
            | DraftError::FileNotRead { .. }
            | DraftError::NotPlaced { .. }
            | DraftError::OtherHead { .. }
            | DraftError::OnItsWay { .. }
            | DraftError::ReplyWaits { .. }
            | DraftError::ReplyOnItsWay { .. }
            | DraftError::DiffNotRead { .. } => InTheWay::ForNow,
            DraftError::NotYours
            | DraftError::AnotherHead { .. }
            | DraftError::NoSuchFile { .. }
            | DraftError::NoPlace { .. }
            | DraftError::InvalidComment { .. }
            | DraftError::NoSuchComment { .. }
            | DraftError::CommentGone { .. }
            | DraftError::NoSuchReview { .. }
            | DraftError::NothingWritten
            | DraftError::NoSuchThread { .. }
            | DraftError::WasSent { .. }
            | DraftError::IsFinished { .. }
            | DraftError::SaysNothing
            | DraftError::NotSent { .. }
            | DraftError::SentToAnother { .. }
            | DraftError::NotResolved { .. }
            | DraftError::IsResolved { .. }
            | DraftError::IsAReply { .. }
            | DraftError::TooManyReplies { .. }
            | DraftError::AnswersFull { .. }
            | DraftError::NeverWent { .. }
            | DraftError::SaysAnother { .. }
            | DraftError::NothingToSend
            | DraftError::OnlyKeep
            | DraftError::TooLong { .. }
            | DraftError::InvalidRequest
            | DraftError::RequestUsed { .. }
            | DraftError::NoSuchRequest { .. }
            | DraftError::EndedOtherwise { .. } => InTheWay::ForGood,
        }
    }

    fn of_marking(why: &NotMarked, refusals: &Refusals) -> Self {
        match why {
            NotMarked::NotUnseen(MarkError::UnknownChange { repository, branch })
            | NotMarked::NotRead(MarkError::UnknownChange { repository, branch })
            | NotMarked::NotUnread(MarkError::UnknownChange { repository, branch })
            | NotMarked::NotSeen(MarkSeenError::UnknownChange { repository, branch })
            | NotMarked::NotViewed(MarkViewedError::UnknownChange { repository, branch }) => {
                refusals.unknown(repository, branch)
            }
            NotMarked::NotAnswered { .. }
            | NotMarked::NotSeen(MarkSeenError::NotRead { .. })
            | NotMarked::NotViewed(MarkViewedError::NoFiles) => Self::ForNow,
            NotMarked::NotSeen(MarkSeenError::NotHeld { .. })
            | NotMarked::NotViewed(
                MarkViewedError::AnotherHead { .. }
                | MarkViewedError::AnotherBase { .. }
                | MarkViewedError::NoSuchFile { .. },
            ) => Self::ForGood,
        }
    }

    pub(crate) fn outcome(self) -> StepOutcome<Operation> {
        match self {
            Self::ForNow => StepOutcome::NotNow,
            Self::ForGood => StepOutcome::Refused,
        }
    }
}

/// What takes `mark` back that an undo or a redo set, when `was` was there before. `other` is what its step had for that.
pub(crate) fn puts_back_again(
    mark: &ChangeMark,
    was: &MarkWas,
    other: Option<ChangeMark>,
) -> Option<ChangeMark> {
    let changed = step_of_mark(mark, was, None).map(|step| step.puts_back);
    changed.or(match mark {
        // It was past that by then, so this is not what moved it.
        ChangeMark::Read(MarkRead {
            moves: MarkMoves::Forward,
            ..
        }) => None,
        ChangeMark::Read(_)
        | ChangeMark::NotRead(_)
        | ChangeMark::Seen(_)
        | ChangeMark::NotSeen(_)
        | ChangeMark::Viewed(_)
        | ChangeMark::NotViewed(_) => other,
    })
}

/// What came of an undo or a redo whose marks were all set, when these take them back. Without one it is no step any more.
pub(crate) fn came_of_marking(back: [Option<ChangeMark>; 2]) -> StepOutcome<Operation> {
    match Marks::of(back) {
        Some(marks) => StepOutcome::Done {
            before: Some(Operation::Mark(Box::new(marks))),
        },
        None => StepOutcome::Refused,
    }
}

/// The undo or the redo that something is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ForHistory {
    pub(crate) step: StepId,
    pub(crate) goes: Goes,
}
