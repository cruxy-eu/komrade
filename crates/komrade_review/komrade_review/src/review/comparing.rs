//! What is new in the files of a change since my last look: when it is worked out, and what is known of it.

use std::sync::Arc;

use komrade_review_diff::{FileSince, NewSince};

use super::{Output, Review};
use crate::change::ChangeId;
use crate::commits::CommitRange;
use crate::files::{ChangeFiles, FilesAtHead};
use crate::marks::{ChangeMarks, FileMarks, SinceSeen, ViewState};

/// What is new in the files that a change has at `now` since it was as `seen` has it.
#[derive(Debug, Clone)]
pub(super) struct Comparison {
    seen: CommitRange,
    now: CommitRange,
    since: SinceSeen,
}

impl Comparison {
    fn is_of(&self, seen: &CommitRange, now: &CommitRange) -> bool {
        self.seen == *seen && self.now == *now
    }
}

impl Review {
    /// How I stand with `files`, the ones of `change`.
    pub(super) fn file_marks(&self, change: &ChangeId, files: &ChangeFiles) -> FileMarks {
        let (ChangeFiles::Ready(files), Some(marks)) = (files, self.marks.get(change)) else {
            return FileMarks::default();
        };
        let viewed = marks.viewed().iter().filter(|(path, mark)| {
            let patch = files.hash_at(path);
            patch.is_some_and(|patch| ViewState::of(Some(mark), patch) == ViewState::Viewed)
        });
        FileMarks {
            since: self.since_seen(change, files),
            viewed: viewed.map(|(path, _)| path.clone()).collect(),
        }
    }

    fn since_seen(&self, change: &ChangeId, files: &FilesAtHead) -> SinceSeen {
        let Some(seen) = self.marks.get(change).and_then(ChangeMarks::seen) else {
            return SinceSeen::NeverSeen;
        };
        if *seen == files.range {
            return SinceSeen::Compared(Arc::new(NewSince {
                files: vec![FileSince::Same; files.files.len()],
                left: Vec::new(),
            }));
        }
        let known = self.compared.get(change);
        known
            .filter(|known| known.is_of(seen, &files.range))
            .map_or(SinceSeen::Comparing, |known| known.since.clone())
    }

    /// Has what is new in `files`, the ones of the followed `change`, worked out, unless that was asked before.
    pub(super) fn ask_what_is_new(
        &mut self,
        change: &ChangeId,
        files: &ChangeFiles,
        outputs: &mut Vec<Output>,
    ) {
        let ChangeFiles::Ready(files) = files else {
            return;
        };
        let Some(seen) = self.marks.get(change).and_then(ChangeMarks::seen) else {
            return;
        };
        let was_asked = self
            .compared
            .get(change)
            .is_some_and(|known| known.is_of(seen, &files.range));
        if *seen == files.range || was_asked {
            return;
        }
        outputs.push(Output::Compare {
            change: change.clone(),
            seen: seen.clone(),
            files: Arc::clone(files),
        });
        let asked = Comparison {
            seen: seen.clone(),
            now: files.range.clone(),
            since: SinceSeen::Comparing,
        };
        self.compared.insert(change.clone(), asked);
    }

    /// What is new in the files of `change` was worked out. An answer about another seen mark or another head than review
    /// waits for came too late, and is left out.
    pub(super) fn was_compared(
        &mut self,
        change: &ChangeId,
        seen: &CommitRange,
        now: &CommitRange,
        since: Option<NewSince>,
    ) {
        if let Some(asked) = self.compared.get_mut(change)
            && asked.is_of(seen, now)
        {
            asked.since = since.map_or(SinceSeen::Lost, |since| {
                SinceSeen::Compared(Arc::new(since))
            });
        }
    }

    /// What was lost of the changes that `are_meant` is asked for again.
    pub(super) fn compare_again(&mut self, are_meant: impl Fn(&ChangeId) -> bool) {
        self.compared
            .retain(|change, known| !are_meant(change) || known.since != SinceSeen::Lost);
    }

    /// Lets go of what was compared with files that review does not hold any more.
    pub(super) fn let_go_of_comparisons(&mut self) {
        let files = &self.files;
        self.compared.retain(|change, known| {
            matches!(files.get(change), Some(ChangeFiles::Ready(files)) if files.range == known.now)
        });
    }
}
