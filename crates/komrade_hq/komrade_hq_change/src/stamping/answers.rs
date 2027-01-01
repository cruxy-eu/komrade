//! Which answer is open under its line.

use std::sync::Arc;

use komrade_hq_shell::ChangeRef;
use komrade_review_api::{Sits, Stands};

use super::Stamping;
use crate::answers::{OpenAnswer, Stamped, Talk};
use crate::drafting::path_of;
use crate::stamps::asks;
use crate::view::FilesView;

impl Stamping {
    /// Opens what was said under the comment `number` of `change`. Another one that was open closes.
    pub(crate) fn open_the_answer(&mut self, change: &ChangeRef, number: u32) {
        self.answer = Some((change.clone(), number));
    }

    pub(crate) fn close_the_answer(&mut self) {
        self.answer = None;
    }

    /// Closes what is open when there is nothing to read any more, or when it is of none of `changes`, which I see.
    pub(crate) fn follow_the_answer(&mut self, changes: &[ChangeRef]) {
        let Some((change, number)) = &self.answer else {
            return;
        };
        let is_there = changes.contains(change)
            // What is being read again is there until review says otherwise.
            && self.threads(change).is_none_or(|threads| {
                let mut threads = threads.iter();
                let found = threads.find(|it| it.thread.comment.number == *number);
                found.is_some_and(|it| Talk::of(&it.thread).is_there())
            });
        if !is_there {
            self.close_the_answer();
        }
    }

    /// Puts what is open into `files`, when the code there has its line.
    pub(super) fn show_the_answer(&self, files: &mut FilesView) {
        let before = files.answer.take();
        files.answer = self.answer_in(files, before.as_deref()).map(Arc::new);
    }

    fn answer_in(&self, files: &FilesView, before: Option<&OpenAnswer>) -> Option<OpenAnswer> {
        let (change, number) = self.answer.as_ref()?;
        let mut threads = self.threads(change)?.iter();
        let found = threads.find(|it| it.thread.comment.number == *number)?;
        match found.thread.stands {
            Stands::Resolved { .. } => return None,
            Stands::NotSent | Stands::OnItsWay | Stands::Sent { .. } => {}
        }
        let Sits::At { place, .. } = &found.sits else {
            return None;
        };
        let stamp = Stamped {
            change,
            path: &path_of(found),
            place,
            asks: asks(found.thread.comment.stamp.as_ref().map(|it| it.kind)),
        };
        let agents = self.agents_of(Some(&files.row));
        OpenAnswer::of(files, &found.thread, stamp, agents, before)
    }
}
