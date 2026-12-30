//! The marks of a change: what sets the read mark, the seen mark and the viewed marks, what takes each back, when they are
//! kept, and when they go.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::Repository;

use super::{Output, Review};
use crate::change::ChangeId;
use crate::commits::CommitRange;
use crate::contracts::ReadError;
use crate::event::ReviewEvent;
use crate::files::{ChangeFiles, FilesAtHead};
use crate::gone::Keeping;
use crate::marks::{ChangeMarks, ViewState};
use crate::request::{Answer, MarkError, MarkSeenError, MarkViewedError, Ticket};
use crate::review_log::ReviewId;
use crate::stores::LoadedChangeMarks;
use crate::vocabulary::CommitId;

/// What someone wants of the seen mark of a change.
#[derive(Debug, Clone)]
pub(super) enum AboutSeen {
    Mark(CommitRange),
    Unmark,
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

/// What the clone of `repository` said when it was asked for both ends of `range`.
struct Looked<'a> {
    range: &'a CommitRange,
    held: &'a Result<(), ReadError>,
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

    /// Sets the read mark of `change` to `head`, and returns the one it replaced.
    pub(super) fn mark_read(
        &mut self,
        change: ChangeId,
        head: CommitId,
        outputs: &mut Vec<Output>,
    ) -> Result<Option<CommitId>, MarkError> {
        if self.changes.get(&change).is_none() {
            return Err(MarkError::UnknownChange { change });
        }
        let replaced = self.marks_to_set(&change).mark_read(head.clone());
        if replaced.as_ref() != Some(&head) {
            self.keep_marks_of(&change, outputs);
            outputs.push(Output::Emit(ReviewEvent::ChangeRead { change, head }));
        }
        Ok(replaced)
    }

    /// Removes the read mark of `change`, and returns it.
    pub(super) fn mark_unread(
        &mut self,
        change: ChangeId,
        outputs: &mut Vec<Output>,
    ) -> Result<Option<CommitId>, MarkError> {
        if self.changes.get(&change).is_none() {
            return Err(MarkError::UnknownChange { change });
        }
        let marks = self.marks.get_mut(&change);
        let removed = marks.and_then(ChangeMarks::mark_unread);
        if removed.is_some() {
            self.keep_marks_of(&change, outputs);
            outputs.push(Output::Emit(ReviewEvent::ChangeMarkedUnread { change }));
        }
        Ok(removed)
    }

    /// Does what `id` wants of the seen mark of `change`, once whatever was asked before of it is done.
    pub(super) fn asked_about_seen(
        &mut self,
        id: Ticket,
        change: ChangeId,
        asked: AboutSeen,
        outputs: &mut Vec<Output>,
    ) {
        let waiting = self.about_seen.entry(change.clone()).or_default();
        waiting.push_back((id, asked));
        if waiting.len() == 1 {
            self.answer_about_seen(&change, None, outputs);
        }
    }

    /// The clone of `repository` was asked whether it holds both ends of `range`: goes on with whoever waits for that.
    pub(super) fn commits_looked_for(
        &mut self,
        repository: &Repository,
        range: &CommitRange,
        held: &Result<(), ReadError>,
        outputs: &mut Vec<Output>,
    ) {
        let waiting = self.about_seen.iter().filter(|(change, asked)| {
            let next = asked.front().map(|(_, asked)| asked);
            change.repository == *repository
                && matches!(next, Some(AboutSeen::Mark(seen)) if seen == range)
        });
        let waiting: Vec<ChangeId> = waiting.map(|(change, _)| change.clone()).collect();
        for change in waiting {
            self.answer_about_seen(&change, Some(Looked { range, held }), outputs);
        }
    }

    /// Answers who asked about the seen mark of `change`, in the order they asked in, up to one that has to wait for its
    /// clone: the change may have moved on since it was on a screen, and undoing sets the mark back to a head from before.
    fn answer_about_seen(
        &mut self,
        change: &ChangeId,
        looked: Option<Looked<'_>>,
        outputs: &mut Vec<Output>,
    ) {
        let Some(mut waiting) = self.about_seen.remove(change) else {
            return;
        };
        while let Some((id, asked)) = waiting.pop_front() {
            let answer = match asked {
                AboutSeen::Unmark => Answer::UnmarkedSeen(self.unmark_seen(change, outputs)),
                AboutSeen::Mark(seen) => match self.may_be_seen(change, &seen, looked.as_ref()) {
                    Some(Ok(())) => {
                        Answer::MarkedSeen(Ok(self.mark_seen(change.clone(), seen, outputs)))
                    }
                    Some(Err(error)) => Answer::MarkedSeen(Err(error)),
                    None => {
                        outputs.push(Output::LookForCommits {
                            repository: change.repository.clone(),
                            range: seen.clone(),
                        });
                        waiting.push_front((id, AboutSeen::Mark(seen)));
                        self.about_seen.insert(change.clone(), waiting);
                        return;
                    }
                },
            };
            outputs.push(Output::Answer { id, answer });
        }
    }

    /// Whether `seen` can be the seen mark of `change`. `None` when its clone has to be asked.
    fn may_be_seen(
        &self,
        change: &ChangeId,
        seen: &CommitRange,
        looked: Option<&Looked<'_>>,
    ) -> Option<Result<(), MarkSeenError>> {
        if self.changes.get(change).is_none() {
            let change = change.clone();
            return Some(Err(MarkSeenError::UnknownChange { change }));
        }
        let files = self.files.get(change).and_then(ChangeFiles::ready);
        if files.is_some_and(|files| files.range == *seen) {
            return Some(Ok(()));
        }
        let looked = looked.filter(|looked| looked.range == seen)?;
        Some(looked.held.clone().map_err(|error| MarkSeenError::NotRead {
            head: seen.head.clone(),
            error,
        }))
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
        let files = self.files_to_view(&change)?;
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

    /// The files of `change` that can be viewed: the ones that review holds.
    fn files_to_view(&self, change: &ChangeId) -> Result<&FilesAtHead, MarkViewedError> {
        let change = change.clone();
        if self.changes.get(&change).is_none() {
            return Err(MarkViewedError::UnknownChange { change });
        }
        let files = self.files.get(&change).and_then(ChangeFiles::ready);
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
