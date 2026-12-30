//! Finishing a draft: the diff that the review is made on is kept first, then the log, and then the seen mark.

use super::{About, DiffNotSaved, Draft, DraftError, Next};
use crate::commits::{ChangeDiff, CommitRange, PatchUpTo};
use crate::contracts::ReadError;
use crate::files::FilesAtHead;
use crate::kept_diff::KeptDiff;
use crate::review::Output;
use crate::review_log::ReviewedDiff;
use crate::vocabulary::DiffState;

/// How far the diff of a review is that I finish. The review is kept once it is ready.
#[derive(Debug, Clone)]
pub(super) enum DiffToKeep {
    Reading(CommitRange),
    Saving(DiffState),
    Ready(Result<ReviewedDiff, DraftError>),
}

impl Draft {
    /// The diffs that its reviews name, and the one of a review that is being finished.
    pub(super) fn diffs(&self) -> impl Iterator<Item = &DiffState> {
        let to_keep = match &self.diff {
            Some(DiffToKeep::Saving(state)) => Some(state),
            Some(DiffToKeep::Ready(Ok(diff))) => diff.state(),
            Some(DiffToKeep::Reading(_) | DiffToKeep::Ready(Err(_))) | None => None,
        };
        // A log that is being saved has what the one before it had.
        self.log.diffs().chain(to_keep)
    }

    /// Whether the diff of the review that is made on `on` is kept. Asks for what is missing.
    pub(super) fn wait_for_diff(
        &mut self,
        on: &CommitRange,
        about: &About<'_>,
        outputs: &mut Vec<Output>,
    ) -> Next {
        if self.diff.is_none() {
            match about.files.filter(|files| files.range == *on) {
                Some(files) => self.keep_diff(files, about.largest_diff, outputs),
                None => {
                    self.diff = Some(DiffToKeep::Reading(on.clone()));
                    outputs.push(Output::ReadDiff {
                        change: self.log.change().clone(),
                        range: on.clone(),
                        most_bytes: about.largest_diff,
                    });
                }
            }
        }
        match self.diff {
            Some(DiffToKeep::Ready(_)) => Next::Now,
            Some(DiffToKeep::Reading(_) | DiffToKeep::Saving(_)) | None => Next::Later,
        }
    }

    /// Has the diff of `files` kept, unless it has more than `most_bytes`.
    fn keep_diff(&mut self, files: &FilesAtHead, most_bytes: usize, outputs: &mut Vec<Output>) {
        let bytes: usize = files.files.iter().map(|it| it.patch.len()).sum();
        self.diff = Some(if bytes > most_bytes {
            DiffToKeep::Ready(Ok(ReviewedDiff::TooLarge { most_bytes }))
        } else {
            let diff = Box::new(KeptDiff::of(files));
            let state = diff.state().clone();
            let change = self.log.change().clone();
            outputs.push(Output::SaveDiff { change, diff });
            DiffToKeep::Saving(state)
        });
    }

    pub(super) fn diff_read(
        &mut self,
        range: &CommitRange,
        diff: Result<PatchUpTo, ReadError>,
        about: &About<'_>,
        outputs: &mut Vec<Output>,
    ) {
        if !matches!(&self.diff, Some(DiffToKeep::Reading(on)) if on == range) {
            return;
        }
        let files = diff.and_then(|diff| match diff {
            PatchUpTo::TooLarge => Ok(None),
            PatchUpTo::Whole(patch) => {
                let commits = Vec::new();
                let files = FilesAtHead::read(range.clone(), ChangeDiff { commits, patch });
                // Nobody made such a patch from the commits.
                files.map(Some).ok_or(ReadError::Failed)
            }
        });
        match files {
            Ok(Some(files)) => self.keep_diff(&files, about.largest_diff, outputs),
            Ok(None) => {
                let most_bytes = about.largest_diff;
                let too_large = ReviewedDiff::TooLarge { most_bytes };
                self.diff = Some(DiffToKeep::Ready(Ok(too_large)));
            }
            Err(error) => {
                let head = range.head.clone();
                self.diff = Some(DiffToKeep::Ready(Err(DraftError::DiffNotRead {
                    head,
                    error,
                })));
            }
        }
    }

    pub(super) fn diff_saved(&mut self, state: &DiffState, saved: Result<(), DiffNotSaved>) {
        if matches!(&self.diff, Some(DiffToKeep::Saving(saving)) if saving == state) {
            self.diff = Some(DiffToKeep::Ready(match saved {
                Ok(()) => Ok(ReviewedDiff::Kept(state.clone())),
                Err(DiffNotSaved) => Err(DraftError::DiffNotSaved),
            }));
        }
    }
}
