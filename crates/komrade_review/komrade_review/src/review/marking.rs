//! The marks of a change: what sets the read mark, the seen mark and the viewed marks, what takes each back, when they are
//! kept, and when they go.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::Repository;

use super::shown::{Held, written_on};
use super::{Output, Review};
use crate::change::ChangeId;
use crate::commits::CommitRange;
use crate::contracts::ReadError;
use crate::event::ReviewEvent;
use crate::files::FilesAtHead;
use crate::gone::Keeping;
use crate::marks::{ChangeMarks, CommitsSince, ViewState};
use crate::request::{
    Answer, MarkError, MarkMoves, MarkSeenError, MarkViewedError, MarkedRead, Ticket,
};
use crate::review_log::ReviewId;
use crate::stores::LoadedChangeMarks;
use crate::vocabulary::CommitId;

/// What someone wants of the read mark or the seen mark of a change.
#[derive(Debug, Clone)]
pub(super) enum AboutMark {
    Read { head: CommitId, moves: MarkMoves },
    NotRead { from: Option<CommitId> },
    Seen(CommitRange),
    NotSeen,
}

impl AboutMark {
    /// Whether what a clone said of `range` is about this one.
    fn waits_for(&self, range: &CommitRange) -> bool {
        match self {
            Self::Seen(seen) => seen == range,
            // Its mark may be another one since: then it is asked for from that one.
            Self::Read { head, .. } => *head == range.head,
            Self::NotRead { .. } | Self::NotSeen => false,
        }
    }
}

/// What review knows of the marks that are kept.
#[derive(Debug, Clone, Default)]
pub(super) enum KeptMarks {
    /// The store did not say them yet in this run.
    #[default]
    NotLoaded,
    /// All of them, `but` those of these changes, which are kept and could not be read. Nothing is written over them: a read
    /// mark that is set by opening a change would take the place of what I have seen and viewed of it.
    Loaded { but: BTreeSet<ChangeId> },
    /// The store gave none, so nobody knows which there are, and nothing is written over any.
    NotRead,
}

/// Whether the seen mark of `review`, the last one of `change`, is still to be set. Of marks that are not known nobody can
/// tell, and nothing is set over those.
pub(super) fn owes_seen_mark(
    kept: &KeptMarks,
    marks: &BTreeMap<ChangeId, ChangeMarks>,
    change: &ChangeId,
    review: ReviewId,
) -> bool {
    let is_known = match kept {
        KeptMarks::Loaded { but } => !but.contains(change),
        KeptMarks::NotLoaded | KeptMarks::NotRead => false,
    };
    is_known && marks.get(change).and_then(ChangeMarks::reviewed) < Some(review)
}

/// What the clone of a change said when it was asked for both ends of `range`.
struct Looked<'a> {
    range: &'a CommitRange,
    held: &'a Result<CommitsSince, ReadError>,
}

/// What has to be known before a mark can be set.
enum Known<T> {
    Yes(T),
    /// Its clone has to be asked for this first.
    Ask(CommitRange),
}

impl Review {
    pub(super) fn marks_loaded(&mut self, kept: LoadedChangeMarks) {
        for marks in kept.marks {
            self.marks.entry(marks.change().clone()).or_insert(marks);
        }
        self.kept_marks = KeptMarks::Loaded {
            but: kept.not_read.into_iter().collect(),
        };
    }

    /// Sets the read mark of `change` to `head`, or leaves it out when it goes to none.
    fn mark_read(
        &mut self,
        change: ChangeId,
        head: Option<CommitId>,
        outputs: &mut Vec<Output>,
    ) -> Result<MarkedRead, MarkError> {
        if self.changes.get(&change).is_none() {
            return Err(MarkError::UnknownChange { change });
        }
        let Some(head) = head else {
            return Ok(MarkedRead {
                was: None,
                is: None,
            });
        };
        let was = self.marks_to_set(&change).mark_read(head.clone());
        if was.as_ref() != Some(&head) {
            self.keep_marks_of(&change, outputs);
            outputs.push(Output::Emit(ReviewEvent::ChangeRead {
                change,
                head: head.clone(),
            }));
        }
        Ok(MarkedRead {
            was,
            is: Some(head),
        })
    }

    /// Removes the read mark of `change`, when it is at `from` if that is said, and returns it.
    fn mark_unread(
        &mut self,
        change: ChangeId,
        from: Option<&CommitId>,
        outputs: &mut Vec<Output>,
    ) -> Result<Option<CommitId>, MarkError> {
        if self.changes.get(&change).is_none() {
            return Err(MarkError::UnknownChange { change });
        }
        let marks = self.marks.get_mut(&change);
        let marks = marks.filter(|marks| from.is_none() || marks.read() == from);
        let removed = marks.and_then(ChangeMarks::mark_unread);
        if removed.is_some() {
            self.keep_marks_of(&change, outputs);
            outputs.push(Output::Emit(ReviewEvent::ChangeMarkedUnread { change }));
        }
        Ok(removed)
    }

    /// Does what `id` wants of a mark of `change`, once whatever was asked before of its marks is done.
    pub(super) fn asked_about_a_mark(
        &mut self,
        id: Ticket,
        change: ChangeId,
        asked: AboutMark,
        outputs: &mut Vec<Output>,
    ) {
        let waiting = self.about_marks.entry(change.clone()).or_default();
        waiting.push_back((id, asked));
        if waiting.len() == 1 {
            self.answer_about_marks(&change, None, outputs);
        }
    }

    /// The clone of `repository` was asked whether it holds both ends of `range`: goes on with whoever waits for that.
    pub(super) fn commits_looked_for(
        &mut self,
        repository: &Repository,
        range: &CommitRange,
        held: &Result<CommitsSince, ReadError>,
        outputs: &mut Vec<Output>,
    ) {
        let waiting = self.about_marks.iter().filter(|(change, asked)| {
            let next = asked.front().map(|(_, asked)| asked);
            change.repository == *repository && next.is_some_and(|next| next.waits_for(range))
        });
        let waiting: Vec<ChangeId> = waiting.map(|(change, _)| change.clone()).collect();
        for change in waiting {
            self.answer_about_marks(&change, Some(Looked { range, held }), outputs);
            if let Ok(commits) = held {
                self.keep_count(&change, range, *commits, outputs);
            }
        }
    }

    /// The clone counted `commits` in `range`, from the read mark of `change` to a head of it. No fetch brings that count for
    /// a head with no base.
    fn keep_count(
        &mut self,
        change: &ChangeId,
        range: &CommitRange,
        commits: CommitsSince,
        outputs: &mut Vec<Output>,
    ) {
        let CommitRange { base: mark, head } = range;
        let is_mark = self.marks.get(change).and_then(ChangeMarks::read) == Some(mark);
        let is_at_head = self.changes.get(change).is_some_and(|it| it.is_at(head));
        if !is_mark || !is_at_head || self.counted_from(change, head, mark).is_some() {
            return;
        }
        let of_head = self.counted.entry((change.clone(), head.clone()));
        of_head.or_default().insert(mark.clone(), Some(commits));
        outputs.push(Output::Emit(ReviewEvent::HeadFetched {
            change: change.clone(),
            head: head.clone(),
        }));
    }

    /// Answers who asked about a mark of `change`, in the order they asked in, up to one that has to wait for its
    /// clone: the change may have moved on since it was on a screen, and undoing sets the mark back to a head from before.
    fn answer_about_marks(
        &mut self,
        change: &ChangeId,
        looked: Option<Looked<'_>>,
        outputs: &mut Vec<Output>,
    ) {
        let Some(mut waiting) = self.about_marks.remove(change) else {
            return;
        };
        while let Some((id, asked)) = waiting.pop_front() {
            let known =
                match &asked {
                    AboutMark::NotRead { from } => Known::Yes(Answer::MarkedUnread(
                        self.mark_unread(change.clone(), from.as_ref(), outputs),
                    )),
                    AboutMark::NotSeen => {
                        Known::Yes(Answer::UnmarkedSeen(self.unmark_seen(change, outputs)))
                    }
                    AboutMark::Read { head, moves } => {
                        match self.goes_to(change, head, moves, looked.as_ref()) {
                            Known::Yes(goes_to) => Known::Yes(Answer::MarkedRead(self.mark_read(
                                change.clone(),
                                goes_to,
                                outputs,
                            ))),
                            Known::Ask(range) => Known::Ask(range),
                        }
                    }
                    AboutMark::Seen(seen) => {
                        match self.may_be_seen(change, seen, looked.as_ref()) {
                            Known::Yes(Ok(())) => Known::Yes(Answer::MarkedSeen(Ok(
                                self.mark_seen(change.clone(), seen.clone(), outputs)
                            ))),
                            Known::Yes(Err(error)) => Known::Yes(Answer::MarkedSeen(Err(error))),
                            Known::Ask(range) => Known::Ask(range),
                        }
                    }
                };
            match known {
                Known::Yes(answer) => outputs.push(Output::Answer { id, answer }),
                Known::Ask(range) => {
                    outputs.push(Output::LookForCommits {
                        repository: change.repository.clone(),
                        range,
                    });
                    waiting.push_front((id, asked));
                    self.about_marks.insert(change.clone(), waiting);
                    return;
                }
            }
        }
    }

    /// Where the read mark of `change` goes when it is asked to `head`: there, or nowhere when it only `moves` forward and
    /// `head` holds nothing past it, or when it moves from another commit alone. None when there is none then.
    ///
    /// When neither of the two is later, as after a rebase, it goes to a head that the change has now, and not to one from
    /// before. So it does when the clone lacks one of them, unless the change has the commit of the mark now too: a head
    /// with no base is never fetched, and would stay unread for ever. A clone that cannot be read moves no mark.
    fn goes_to(
        &self,
        change: &ChangeId,
        head: &CommitId,
        moves: &MarkMoves,
        looked: Option<&Looked<'_>>,
    ) -> Known<Option<CommitId>> {
        let known = self.changes.get(change);
        let mark = self.marks.get(change).and_then(ChangeMarks::read);
        match moves {
            MarkMoves::Forward => {}
            MarkMoves::From(from) if mark != Some(from) => return Known::Yes(mark.cloned()),
            MarkMoves::From(_) | MarkMoves::Anywhere => return Known::Yes(Some(head.clone())),
        }
        let (Some(known), Some(mark)) = (known, mark) else {
            return Known::Yes(Some(head.clone()));
        };
        if mark == head {
            return Known::Yes(Some(head.clone()));
        }
        let range = CommitRange {
            base: mark.clone(),
            head: head.clone(),
        };
        let Some(looked) = looked.filter(|looked| *looked.range == range) else {
            return Known::Ask(range);
        };
        let is_later = match looked.held {
            Ok(CommitsSince::Counted(past)) => *past > 0,
            Ok(CommitsSince::NotAnAncestor) => known.is_at(head),
            Err(ReadError::NotFetched) => known.is_at(head) && !known.is_at(mark),
            Err(ReadError::Failed) => false,
        };
        Known::Yes(Some(match is_later {
            true => range.head,
            false => range.base,
        }))
    }

    /// Whether `seen` can be the seen mark of `change`.
    fn may_be_seen(
        &self,
        change: &ChangeId,
        seen: &CommitRange,
        looked: Option<&Looked<'_>>,
    ) -> Known<Result<(), MarkSeenError>> {
        if self.changes.get(change).is_none() {
            let change = change.clone();
            return Known::Yes(Err(MarkSeenError::UnknownChange { change }));
        }
        if self.files_at(change, seen).is_some() {
            return Known::Yes(Ok(()));
        }
        let Some(looked) = looked.filter(|looked| looked.range == seen) else {
            return Known::Ask(seen.clone());
        };
        Known::Yes(match looked.held {
            Ok(_) => Ok(()),
            Err(error) => Err(MarkSeenError::NotRead {
                head: seen.head.clone(),
                error: error.clone(),
            }),
        })
    }

    /// `review` of `change` was finished on `on`: I have seen it so. One write of the marks keeps both, so whether the mark
    /// is still to be set is known for certain after a restart.
    pub(super) fn mark_reviewed(
        &mut self,
        change: &ChangeId,
        review: ReviewId,
        on: CommitRange,
        outputs: &mut Vec<Output>,
    ) {
        let marks = self.marks_to_set(change);
        marks.note_reviewed(review);
        let replaced = marks.mark_seen(on.clone());
        self.keep_marks_of(change, outputs);
        if replaced.as_ref() != Some(&on) {
            let change = change.clone();
            outputs.push(Output::Emit(ReviewEvent::ChangeSeen { change, seen: on }));
        }
    }

    /// The log of `change` was read: sets the seen mark of its last review when that was never kept, because the daemon
    /// ended before or the marks could not be written.
    pub(super) fn set_owed_seen_mark(&mut self, change: &ChangeId, outputs: &mut Vec<Output>) {
        let Some((review, on)) = self.drafts.last_review(change) else {
            return;
        };
        if !owes_seen_mark(&self.kept_marks, &self.marks, change, review) {
            return;
        }
        // What I did with the mark in this run came after that review, which was finished in one before.
        let on = match self.seen_by_hand.contains(change) {
            false => on.clone(),
            true => match self.marks.get(change).and_then(ChangeMarks::seen) {
                Some(seen) => seen.clone(),
                None => {
                    self.marks_to_set(change).note_reviewed(review);
                    self.keep_marks_of(change, outputs);
                    return;
                }
            },
        };
        self.mark_reviewed(change, review, on, outputs);
    }

    /// Sets the seen mark of the known `change` to `seen`, and returns the one it replaced.
    fn mark_seen(
        &mut self,
        change: ChangeId,
        seen: CommitRange,
        outputs: &mut Vec<Output>,
    ) -> Option<CommitRange> {
        self.seen_by_hand.insert(change.clone());
        let replaced = self.marks_to_set(&change).mark_seen(seen.clone());
        if replaced.as_ref() != Some(&seen) {
            self.keep_marks_of(&change, outputs);
            outputs.push(Output::Emit(ReviewEvent::ChangeSeen { change, seen }));
        }
        replaced
    }

    /// Removes the seen mark of `change`, and returns it.
    fn unmark_seen(
        &mut self,
        change: &ChangeId,
        outputs: &mut Vec<Output>,
    ) -> Result<Option<CommitRange>, MarkError> {
        if self.changes.get(change).is_none() {
            let change = change.clone();
            return Err(MarkError::UnknownChange { change });
        }
        self.seen_by_hand.insert(change.clone());
        let marks = self.marks.get_mut(change);
        let Some(seen) = marks.and_then(ChangeMarks::unmark_seen) else {
            return Ok(None);
        };
        self.keep_marks_of(change, outputs);
        outputs.push(Output::Emit(ReviewEvent::ChangeMarkedUnseen {
            change: change.clone(),
            seen: seen.clone(),
        }));
        Ok(Some(seen))
    }

    /// Marks the file at `path` as viewed, as the change has it at `at`, and returns whether it was before.
    ///
    /// That is what was on the screen. When review holds something else by now, nobody viewed what it has.
    pub(super) fn mark_viewed(
        &mut self,
        change: ChangeId,
        at: &CommitRange,
        path: String,
        outputs: &mut Vec<Output>,
    ) -> Result<ViewState, MarkViewedError> {
        let files = match self.files_at(&change, at) {
            Some(files) if self.changes.get(&change).is_some() => files,
            Some(_) | None => self.files_to_view(&change)?,
        };
        let now = &files.range;
        if at.head != now.head {
            return Err(MarkViewedError::AnotherHead {
                head: at.head.clone(),
                now: now.head.clone(),
            });
        }
        if at.base != now.base {
            return Err(MarkViewedError::AnotherBase {
                base: at.base.clone(),
                now: now.base.clone(),
            });
        }
        let Some(patch) = files.hash_at(&path).copied() else {
            return Err(MarkViewedError::NoSuchFile { path });
        };
        let marks = self.marks_to_set(&change);
        let before = ViewState::of(marks.viewed().get(&path), &patch);
        if before == ViewState::NotViewed {
            marks.mark_viewed(path.clone(), patch);
            self.keep_marks_of(&change, outputs);
            outputs.push(Output::Emit(ReviewEvent::FileViewed { change, path }));
        }
        Ok(before)
    }

    /// Removes the viewed mark of the file at `path`, and returns whether the file was viewed. A mark of a file that has
    /// another patch by now, or that left the change, goes too.
    pub(super) fn unmark_viewed(
        &mut self,
        change: ChangeId,
        path: String,
        outputs: &mut Vec<Output>,
    ) -> Result<ViewState, MarkViewedError> {
        let files = self.files_to_view(&change);
        let files = files.map(|files| files.hash_at(&path).copied());
        if let Err(error @ MarkViewedError::UnknownChange { .. }) = files {
            return Err(error);
        }
        let marks = self.marks.get_mut(&change);
        let removed = marks.and_then(|marks| marks.unmark_viewed(&path));
        let before = match (&removed, files) {
            (mark, Ok(Some(patch))) => ViewState::of(mark.as_ref(), &patch),
            // Nothing that is held says that it is another one now.
            (Some(_), Ok(None) | Err(_)) => ViewState::Viewed,
            (None, Ok(None)) => return Err(MarkViewedError::NoSuchFile { path }),
            (None, Err(error)) => return Err(error),
        };
        if removed.is_some() {
            self.keep_marks_of(&change, outputs);
            outputs.push(Output::Emit(ReviewEvent::FileMarkedUnviewed {
                change,
                path,
            }));
        }
        Ok(before)
    }

    /// The files of `change` that can be viewed: the ones that whoever began to follow it last is shown.
    fn files_to_view(&self, change: &ChangeId) -> Result<&FilesAtHead, MarkViewedError> {
        let change = change.clone();
        let Some(content) = self.contents.get(&change) else {
            return Err(MarkViewedError::UnknownChange { change });
        };
        let head = written_on(content, self.followed_last.get(&change));
        let files = self.files.get(&(change.clone(), head));
        let files = files.and_then(Held::ready);
        Ok(files.ok_or(MarkViewedError::NoFiles { change })?)
    }

    /// The marks of `change`, to set one of them.
    fn marks_to_set(&mut self, change: &ChangeId) -> &mut ChangeMarks {
        self.marks
            .entry(change.clone())
            .or_insert_with(|| ChangeMarks::new(change.clone(), None, None))
    }

    /// Has the marks of `change` kept as they are now, or removed when none is left.
    fn keep_marks_of(&mut self, change: &ChangeId, outputs: &mut Vec<Output>) {
        let Some(marks) = self.marks.get(change) else {
            return;
        };
        let kept = if marks.is_empty() {
            self.marks.remove(change);
            Output::RemoveChangeMarks(change.clone())
        } else {
            Output::SaveChangeMarks(marks.clone())
        };
        if self.may_write_marks_of(change) {
            outputs.push(kept);
        }
    }

    fn may_write_marks_of(&self, change: &ChangeId) -> bool {
        match &self.kept_marks {
            KeptMarks::NotLoaded => true,
            KeptMarks::Loaded { but } => !but.contains(change),
            KeptMarks::NotRead => false,
        }
    }

    /// Whether review knows every mark of the changes of `repository`.
    pub(super) fn knows_marks_of(&self, repository: &Repository) -> bool {
        match &self.kept_marks {
            KeptMarks::Loaded { but } => !but.iter().any(|it| it.repository == *repository),
            KeptMarks::NotLoaded | KeptMarks::NotRead => false,
        }
    }

    /// Notes with the marks of each change whether it is gone, and lets go of those of one that is for too long.
    pub(super) fn follow_up_marks(
        &mut self,
        kept: Vec<(ChangeId, Keeping)>,
        outputs: &mut Vec<Output>,
    ) {
        for (change, keeping) in kept {
            match keeping {
                Keeping::AsItWas => {}
                Keeping::Noted { gone_since } => {
                    if let Some(marks) = self.marks.get_mut(&change) {
                        marks.note_gone(gone_since);
                    }
                    self.keep_marks_of(&change, outputs);
                }
                Keeping::Over => {
                    self.marks.remove(&change);
                    self.counted.retain(|(counted, _), _| *counted != change);
                    if self.may_write_marks_of(&change) {
                        outputs.push(Output::RemoveChangeMarks(change));
                    }
                }
            }
        }
    }
}
