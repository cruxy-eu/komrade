//! What is new in the files of a change since my last look: when it is worked out, and what is known of it.

use std::sync::Arc;

use komrade_review_diff::{FileSince, NewSince};

use super::shown::Held;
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
        let of_change = self.compared.iter().filter(|((of, _), _)| of == change);
        of_change
            .map(|(_, known)| known)
            .find(|known| known.is_of(seen, &files.range))
            .map_or(SinceSeen::Comparing, |known| known.since.clone())
    }

    /// Has what is new in the files that the followers of `change` are shown worked out, unless that was asked before.
    pub(super) fn ask_what_is_new(&mut self, change: &ChangeId, outputs: &mut Vec<Output>) {
        let Some(seen) = self.marks.get(change).and_then(ChangeMarks::seen) else {
            return;
        };
        for head in self.heads_shown(change) {
            let key = (change.clone(), head);
            let Some(files) = self.files.get(&key).and_then(Held::ready) else {
                continue;
            };
            let known = self.compared.get(&key);
            if *seen == files.range || known.is_some_and(|it| it.is_of(seen, &files.range)) {
                continue;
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
            self.compared.insert(key, asked);
        }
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
        let since = since.map_or(SinceSeen::Lost, |since| {
            SinceSeen::Compared(Arc::new(since))
        });
        for ((of, _), asked) in &mut self.compared {
            if of == change && asked.is_of(seen, now) {
                asked.since = since.clone();
            }
        }
    }

    /// What was lost of the changes that `are_meant` is asked for again.
    pub(super) fn compare_again(&mut self, are_meant: impl Fn(&ChangeId) -> bool) {
        self.compared
            .retain(|(change, _), known| !are_meant(change) || known.since != SinceSeen::Lost);
    }

    /// Lets go of what was compared with files that review does not hold any more.
    pub(super) fn let_go_of_comparisons(&mut self) {
        let files = &self.files;
        self.compared.retain(|key, known| {
            let files = files.get(key).and_then(Held::ready);
            files.is_some_and(|files| files.range == known.now)
        });
    }
}
