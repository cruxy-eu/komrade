//! Finishing a review: which code the strip is about, which stays on the screen while it is open, and the strip itself.

use komrade_hq_shell::ChangeRef;
use komrade_review_api::{ChangeFiles, FilesMarked, ReadState, Threads};

use super::new_files::Before;
use super::{ChangeEvent, ChangeState, Held, HeldFiles, HeldIs, Jumping, Took, names};
use crate::drafting::Heard;
use crate::finishing::{self, FinishingCommand, FinishingView};
use crate::view::Missing;

/// What the stream said of the files of a change while its code stayed as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Newer {
    files: ChangeFiles,
}

/// What becomes of other code of a change than is on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OtherCode {
    Shows,
    /// I am finishing a review of what I see.
    Waits,
}

impl Newer {
    fn stands(&self) -> finishing::Newer {
        let why = match &self.files {
            ChangeFiles::Ready(_) | ChangeFiles::Fetching { .. } => return finishing::Newer::Waits,
            ChangeFiles::NoPullRequest => Missing::NoPullRequest,
            ChangeFiles::NoBase { .. } => Missing::NoBase,
            ChangeFiles::TooLarge { .. } => Missing::TooLarge,
            ChangeFiles::Unavailable { reason, .. } => Missing::Unavailable(*reason),
        };
        finishing::Newer::CannotBeShown { why }
    }

    pub(super) fn is_marked(&mut self, marked: &FilesMarked) {
        if let ChangeFiles::Ready(at) = &mut self.files
            && (&at.head, &at.base) == (&marked.head, &marked.base)
        {
            at.fetched_at = marked.fetched_at;
            at.marks = marked.marks.clone();
        }
    }
}

impl Held {
    /// The commit that its files are of, and the one that it is compared with.
    fn range(&self) -> Option<(&str, &str)> {
        match &self.files {
            HeldFiles::At { head, base, .. } => Some((head, base)),
            HeldFiles::NotSaid
            | HeldFiles::NoPullRequest
            | HeldFiles::NoBase
            | HeldFiles::Fetching
            | HeldFiles::TooLarge
            | HeldFiles::Unavailable(_) => None,
        }
    }

    /// Takes in how the files stand, or keeps that when it is other code and `other` says so. When the change goes back to the
    /// code on the screen, what was kept of what I wrote goes to `heard`.
    pub(super) fn take_or_hold(
        &mut self,
        files: ChangeFiles,
        other: OtherCode,
        heard: &mut Heard,
    ) -> Took {
        let is_other = match (&files, self.range()) {
            (_, None) => false,
            (ChangeFiles::Ready(at), Some(range)) => (at.head.as_str(), at.base.as_str()) != range,
            // It says what comes, and the code stays until that is there.
            (ChangeFiles::Fetching { .. }, Some(_)) => false,
            (
                ChangeFiles::NoPullRequest
                | ChangeFiles::NoBase { .. }
                | ChangeFiles::TooLarge { .. }
                | ChangeFiles::Unavailable { .. },
                Some(_),
            ) => true,
        };
        match (other, is_other) {
            (OtherCode::Waits, true) => {
                self.newer = Some(Newer { files });
                Took::NothingOfItsFiles
            }
            (OtherCode::Waits | OtherCode::Shows, _) => {
                if let ChangeFiles::Ready(_) = &files {
                    self.newer = None;
                    heard.newer_code_shows();
                }
                self.take_files(files)
            }
        }
    }

    /// Hears what I wrote, or keeps it with the code that it is on.
    pub(super) fn hear_or_hold(&mut self, threads: Threads, heard: &mut Heard) {
        match self.newer {
            Some(_) => heard.hear_of_newer_code(threads),
            None => heard.hear(threads),
        }
    }
}

impl ChangeState {
    /// Whether I can finish a review of the change that I am at: its code is in front of me.
    pub fn can_be_reviewed(&self) -> bool {
        let held = self.on.as_ref().and_then(|on| self.held.get(on));
        self.code_is_in_front() && held.is_some_and(|it| it.range().is_some())
    }

    /// The strip in which I finish a review, while it is open.
    pub fn finishing(&self) -> Option<FinishingView> {
        let change = self.stamping.reviewed()?;
        let changes = self.subject.changes();
        let at = changes.iter().position(|it| it == change)?;
        let repository = (changes.len() > 1).then(|| names(changes).remove(at));
        let held = self.held.get(change)?;
        let newer = held.newer.as_ref();
        let newer = newer.map_or(finishing::Newer::Nothing, Newer::stands);
        let along = self.stamping.goes_along(self.subject.row(), change);
        self.stamping.finishing().view(
            (repository, held.heads.last_verdict.clone()),
            (newer, held.heads.state),
            along,
        )
    }

    pub(super) fn run_in_the_review(&mut self, command: FinishingCommand) -> Option<ChangeEvent> {
        match command {
            FinishingCommand::Open => {
                let on = self.on.clone().filter(|_| self.can_be_reviewed())?;
                let state = self.stands_with(&on);
                self.stamping.open_the_review(on, state);
                return Some(ChangeEvent::ReviewOpened);
            }
            FinishingCommand::Finish => {
                let held = self.held.get(self.stamping.reviewed()?)?;
                let range = held.range()?;
                let row = self.subject.row()?;
                self.stamping.finish_the_review(row, range);
            }
            FinishingCommand::ShowNewer => {
                let change = self.stamping.reviewed()?.clone();
                self.show_newer(&change);
                let state = self.stands_with(&change);
                self.stamping.review_shows_newer(state);
            }
            FinishingCommand::Choose { .. }
            | FinishingCommand::WordsTyped { .. }
            | FinishingCommand::LeaveWords
            | FinishingCommand::Close
            | FinishingCommand::Nothing => self.stamping.run_in_the_review(command),
        }
        None
    }

    fn stands_with(&self, change: &ChangeRef) -> Option<ReadState> {
        self.held.get(change)?.heads.state
    }

    /// What becomes of other code of `change` that its stream says now.
    pub(super) fn other_code_of(&self, change: &ChangeRef) -> OtherCode {
        match self.stamping.reviewed() == Some(change) {
            true => OtherCode::Waits,
            false => OtherCode::Shows,
        }
    }

    /// The changes whose code is in front of me.
    pub(super) fn with_code_in_front(&self) -> Vec<ChangeRef> {
        if !self.code_is_in_front() {
            return Vec::new();
        }
        let has_code = |it: &&ChangeRef| self.held.get(it).is_some_and(|it| it.range().is_some());
        self.subject
            .changes()
            .iter()
            .filter(has_code)
            .cloned()
            .collect()
    }

    /// Shows what waited, of every change whose review I am not finishing any more.
    pub(super) fn let_newer_code_in(&mut self) {
        let waits = self.held.iter().filter(|(_, held)| held.newer.is_some());
        let waits = waits.filter(|(change, _)| self.other_code_of(change) == OtherCode::Shows);
        let waits: Vec<ChangeRef> = waits.map(|(change, _)| change.clone()).collect();
        for change in waits {
            self.show_newer(&change);
        }
    }

    /// Shows what waited of `change`.
    fn show_newer(&mut self, change: &ChangeRef) {
        let is_shown = self.subject.changes().contains(change);
        let before = is_shown.then(|| self.before());
        let Some(held) = self.held.get_mut(change) else {
            return;
        };
        let Some(Newer { files }) = held.newer.take() else {
            return;
        };
        self.stamping.heard(change).newer_code_shows();
        let took = held.take_files(files);
        self.took(change, took, before);
    }

    /// The files of `change` are other ones, as `took` says. `before` is what was listed until then, when it is shown.
    pub(super) fn took(&mut self, change: &ChangeRef, took: Took, before: Option<Before>) {
        let says_more_of_its_files = match took {
            Took::NothingOfItsFiles => false,
            Took::Marks => {
                self.marking.heard(change);
                true
            }
            Took::OtherFiles => {
                self.whole_files.retain(|(of, _), _| of != change);
                self.marking.heard(change);
                true
            }
        };
        if let Some(before) = before {
            let is_another =
                self.list_what_was_not_sent() && before.shows.takes_in_what_was_not_sent();
            if is_another || says_more_of_its_files {
                self.renew_the_list(&before, Jumping::Stays);
            }
        }
    }

    /// Asks review for the next thing that I did.
    pub(super) fn write_on(&mut self) -> Vec<ChangeEvent> {
        let held = &self.held;
        let head_of = |change: &ChangeRef| held.get(change)?.head();
        let seen = self.subject.changes();
        let gone = &self.gone;
        // Its stream ends when I see it no more.
        let says_more = |change: &ChangeRef| {
            let is_followed = match held.get(change).map(|it| it.is) {
                Some(HeldIs::Current) => true,
                Some(HeldIs::FromBefore) | None => false,
            };
            is_followed && seen.contains(change) && !gone.contains(change)
        };
        self.stamping.write_on(seen, head_of, says_more)
    }
}
