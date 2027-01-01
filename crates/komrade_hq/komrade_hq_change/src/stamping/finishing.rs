//! Finishing a review with what I wrote on the code: the strip of it, and what goes along.

use komrade_hq_shell::{ChangeRef, RowId, Toast, ToastSubject, ToastTone};
use komrade_review_api::{ReadState, StampKind, Stands, ThreadNow, Threads};

use super::{KeysAre, Stamping, named};
use crate::drafting::{Heard, Intent, NotWritten, Wrote};
use crate::finishing::{self, Along, Finish, Finishing, FinishingCommand, HeardIn};
use crate::sending::Sends;
use crate::state::ChangeEvent;
use crate::words;

impl Stamping {
    pub(crate) fn finishing(&self) -> &Finishing {
        &self.finishing
    }

    /// The change that the strip is open for. Its code stays as it is.
    pub(crate) fn reviewed(&self) -> Option<&ChangeRef> {
        self.finishing.change()
    }

    /// Opens the strip for `change`. What was open over the code closes, and words that I write there are kept.
    pub(crate) fn open_the_review(&mut self, change: ChangeRef, state: Option<ReadState>) {
        self.keep_the_words();
        self.close_the_list();
        self.close_the_ring();
        self.finishing.open(change, state);
    }

    /// Does what needs nothing but the strip.
    pub(crate) fn run_in_the_review(&mut self, command: FinishingCommand) {
        match command {
            FinishingCommand::Choose { verdict } => {
                self.fields += 1;
                self.finishing.choose(verdict, self.fields);
            }
            FinishingCommand::WordsTyped { words } => self.finishing.words_typed(words),
            FinishingCommand::LeaveWords => self.finishing.leave_the_words(),
            FinishingCommand::Close => self.finishing.close(),
            FinishingCommand::Open
            | FinishingCommand::Finish
            | FinishingCommand::ShowNewer
            | FinishingCommand::Nothing => {}
        }
    }

    /// The strip shows newer code from now on, with which I stand as `state` says.
    pub(crate) fn review_shows_newer(&mut self, state: Option<ReadState>) {
        self.finishing.shows_newer(state);
    }

    /// Finishes the review of what is on the screen, `head` compared with `base`, in `row`.
    pub(crate) fn finish_the_review(&mut self, row: &RowId, (head, base): (&str, &str)) {
        let Some(finish) = self.finishing.finish(head, base) else {
            return;
        };
        let to = self.goes_to_whom(Some(row));
        let along = Sends::along(row.clone(), finish.change.clone(), to);
        self.drafting.push(Intent::Finish {
            finish: Box::new(finish),
            along: Box::new(along),
        });
    }

    /// The strip goes with the code of its change. `code` are the changes whose code is in front, and `when_closed` what the
    /// keys are meant for when it closes now while I write.
    pub(crate) fn follow_the_review(&mut self, code: &[ChangeRef], when_closed: KeysAre) {
        let Some(change) = self.finishing.change() else {
            return;
        };
        if code.contains(change) {
            return;
        }
        if self.finishing.field().is_some() {
            self.keys = when_closed;
        }
        self.finishing.close();
    }

    /// What of mine on `change`, which is one of `row`, would go along now.
    pub(crate) fn goes_along(&self, row: Option<&RowId>, change: &ChangeRef) -> Along {
        if self.drafting.waits_before_the_review(change) {
            return Along::NotKnownYet;
        }
        let threads = match self.heard.get(change).map(Heard::to_send) {
            Some(Threads::Ready { threads }) => threads,
            Some(Threads::Loading | Threads::NotRead) | None => return Along::NotKnownYet,
        };
        let waits: Vec<&ThreadNow> = threads
            .iter()
            .filter(|it| it.thread.stands == Stands::NotSent)
            .collect();
        if !waits.iter().any(|it| asks_for_something(it)) {
            return Along::Nothing;
        }
        let count = waits.len();
        match self.goes_to_whom(row) {
            Some(to) => Along::Stamps { count, to },
            None => Along::Nobody { count },
        }
    }

    /// Takes in what came of `finish`. Once it is kept, `along` goes.
    pub(super) fn was_finished(
        &mut self,
        finish: Finish,
        along: Sends,
        answer: &Result<Wrote, NotWritten>,
        seen: &[ChangeRef],
    ) -> Vec<ChangeEvent> {
        let change = finish.change.clone();
        let about = ToastSubject::new(format!("review:{change}"));
        let why = match answer {
            Ok(_) => {
                self.finishing.was_kept(&change);
                if self.has_something_for(&along) {
                    // It takes all that was not sent, and what I wrote meanwhile is of the next review.
                    self.drafting.resume(Intent::Send(Box::new(along)));
                }
                return vec![ChangeEvent::Unsay(about)];
            }
            Err(why) => why,
        };
        match self.finishing.was_not_kept(finish, why) {
            HeardIn::TheStrip => vec![ChangeEvent::Unsay(about)],
            HeardIn::Elsewhere => {
                let reason = words::not_written(why);
                vec![ChangeEvent::Say(Toast {
                    about,
                    tone: ToastTone::Failed,
                    title: finishing::words::not_finished(why).to_owned(),
                    reason: words::of_change(&change, named(&change, seen), reason),
                    button: None,
                })]
            }
        }
    }

    /// Whether something goes with `sends`, or was on its way already. The strip said so before when nothing does.
    fn has_something_for(&self, sends: &Sends) -> bool {
        let threads = match self.heard.get(sends.change()).map(Heard::to_send) {
            Some(Threads::Ready { threads }) => threads,
            // Review knows, or says why not.
            Some(Threads::Loading | Threads::NotRead) | None => return sends.has_somebody(),
        };
        threads.iter().any(|it| match it.thread.stands {
            Stands::OnItsWay => true,
            Stands::NotSent => sends.has_somebody() && asks_for_something(it),
            Stands::Sent { .. } | Stands::Resolved { .. } => false,
        })
    }
}

/// A Keep asks for nothing by itself.
fn asks_for_something(it: &ThreadNow) -> bool {
    let kind = it.thread.comment.stamp.as_ref().map(|stamp| stamp.kind);
    kind != Some(StampKind::Keep)
}
