//! Sending what I wrote on the code: of each change in turn, what is on its way first, and then the rest.
//!
//! Three things are asked for each message: review hands over what was not sent, the mail takes it, and review is told how
//! that ended. When that is not known nothing ended, and the next time the same message goes again, which the mail sends once.

use std::collections::VecDeque;

use komrade_hq_shell::{ChangeRef, RowId};
use komrade_kernel::Address;
use komrade_review_api::{DraftError, EndSending, Sending, SendingEnded, Stands, Threads};

use crate::drafting::{Mailed, Mailing, NotWritten, Since, Take, Write, Wrote};

/// Sending what was not sent of some changes, and how far that is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sends {
    /// The row that they are the changes of.
    row: RowId,
    change: ChangeRef,
    /// The changes after it.
    rest: VecDeque<ChangeRef>,
    /// None when their workspace is not there.
    to: Option<Address>,
    next: Next,
    so_far: SoFar,
}

/// What is asked for next.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Next {
    Take,
    Mail {
        sending: Sending,
        since: Since,
    },
    End {
        sending: Sending,
        since: Since,
        how: SendingEnded,
        /// Why the mail did not take it.
        refused: Option<String>,
    },
    /// Go to the next change.
    Leave,
}

/// What I was told, or see, of what I asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SoFar {
    Nothing,
    /// There was a stamp, and Keep asks for nothing by itself.
    OnlyKeep,
    Something,
}

/// Why nothing was sent, or not all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CannotSend {
    NothingToSend,
    OnlyKeep,
    /// The daemon did not say yet what I wrote.
    StillRead,
    /// No workspace has the change.
    NoWorkspace,
    /// Review does not hand it over.
    NotTaken {
        why: NotWritten,
    },
    /// The mail does not take it, so it was not sent.
    Refused {
        reason: String,
    },
    /// It stays on its way until I send again.
    MayBeSent {
        reason: String,
    },
    /// Review was not told how it ended, so that stays on its way too.
    NotEnded {
        why: NotWritten,
    },
}

/// The changes that were to be sent after the one where it stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Behind {
    Nothing,
    OtherChanges,
}

/// What comes of sending on.
pub(crate) enum Comes {
    Asks(Sends, Box<Write>),
    GoesOn(Sends, Option<CannotSend>),
    Ends(Option<CannotSend>),
}

impl Sends {
    /// Sends what was not sent of `changes`, which are those of `row`, to `to`. None when there is no change.
    pub(crate) fn new(row: RowId, changes: &[ChangeRef], to: Option<Address>) -> Option<Self> {
        let mut rest: VecDeque<ChangeRef> = changes.iter().cloned().collect();
        Some(Self {
            row,
            change: rest.pop_front()?,
            rest,
            to,
            next: Next::Take,
            so_far: SoFar::Nothing,
        })
    }

    /// Sends what goes along with a review of `change`. I am not told when that is nothing.
    pub(crate) fn along(row: RowId, change: ChangeRef, to: Option<Address>) -> Self {
        Self {
            row,
            change,
            rest: VecDeque::new(),
            to,
            next: Next::Take,
            so_far: SoFar::Something,
        }
    }

    pub(crate) fn change(&self) -> &ChangeRef {
        &self.change
    }

    /// Every change that it is still to go to, with the one it is at.
    pub(crate) fn changes(&self) -> impl Iterator<Item = &ChangeRef> {
        std::iter::once(&self.change).chain(&self.rest)
    }

    pub(crate) fn row(&self) -> &RowId {
        &self.row
    }

    /// Whether somebody is there to send more to.
    pub(crate) fn has_somebody(&self) -> bool {
        self.to.is_some()
    }

    /// How many had no room in the message that the mail is asked to take. None are said of one that was on its way from
    /// before: what is left goes right after it.
    pub(crate) fn had_no_room(&self) -> Option<u32> {
        match &self.next {
            Next::Mail {
                sending,
                since: Since::Now,
            } => Some(sending.left),
            Next::Mail {
                since: Since::Before,
                ..
            }
            | Next::Take
            | Next::End { .. }
            | Next::Leave => None,
        }
    }

    /// What is left when it stops at the change it is at.
    pub(crate) fn leaves_behind(&self) -> Behind {
        match self.rest.is_empty() {
            true => Behind::Nothing,
            false => Behind::OtherChanges,
        }
    }

    /// What comes of it now that its turn is there, while the change it is at has `threads`. `requests` is how many requests
    /// there were.
    pub(crate) fn comes(self, threads: &Threads, requests: &mut u64) -> Comes {
        match &self.next {
            Next::Take => self.takes(threads, requests),
            Next::Mail { sending, .. } => {
                let mail = Write::Mail(Mailing {
                    change: self.change.clone(),
                    sending: sending.clone(),
                });
                Comes::Asks(self, Box::new(mail))
            }
            Next::End { sending, how, .. } => {
                let end = Write::End(EndSending {
                    repository: self.change.repository.clone(),
                    branch: self.change.branch.clone(),
                    request: sending.request.clone(),
                    ended: how.clone(),
                });
                Comes::Asks(self, Box::new(end))
            }
            Next::Leave => self.leaves(None),
        }
    }

    fn takes(self, threads: &Threads, requests: &mut u64) -> Comes {
        let stand = |wanted: &Stands| match threads {
            Threads::Ready { threads } => threads.iter().any(|it| it.thread.stands == *wanted),
            Threads::Loading => false,
            // Review reads it again when it is asked, or says why not.
            Threads::NotRead => true,
        };
        if *threads == Threads::Loading {
            return self.told().leaves(Some(CannotSend::StillRead));
        }
        let is_on_its_way = stand(&Stands::OnItsWay);
        if !is_on_its_way && !stand(&Stands::NotSent) {
            return self.leaves(None);
        }
        // What is on its way goes to the address that it was taken for, also when that is gone: only the mail knows
        // whether it went before.
        if self.to.is_none() && !is_on_its_way {
            return self.told().leaves(Some(CannotSend::NoWorkspace));
        }
        *requests += 1;
        let take = Write::Take(Take {
            change: self.change.clone(),
            request: *requests,
            to: self.to.clone(),
        });
        Comes::Asks(self, Box::new(take))
    }

    /// Goes to the next change, or ends.
    fn leaves(mut self, why: Option<CannotSend>) -> Comes {
        if let Some(change) = self.rest.pop_front() {
            self.change = change;
            self.next = Next::Take;
            return Comes::GoesOn(self, why);
        }
        Comes::Ends(why.or(match self.so_far {
            SoFar::Something => None,
            SoFar::OnlyKeep => Some(CannotSend::OnlyKeep),
            SoFar::Nothing => Some(CannotSend::NothingToSend),
        }))
    }

    /// I was told something, or something went.
    fn told(self) -> Self {
        Self {
            so_far: SoFar::Something,
            ..self
        }
    }

    fn then(self, next: Next) -> Option<Self> {
        Some(Self { next, ..self }.told())
    }

    /// What was asked for last is answered. Says how it goes on, unless it stops here, and what I am told.
    pub(crate) fn answered(
        mut self,
        answer: Result<Wrote, NotWritten>,
    ) -> (Option<Self>, Option<CannotSend>) {
        let next = std::mem::replace(&mut self.next, Next::Leave);
        match (next, answer) {
            (Next::Take, Ok(Wrote::Taken { sending, since })) => {
                let sending = *sending;
                (self.then(Next::Mail { sending, since }), None)
            }
            // Without anybody to send to it was asked only for what is on its way, and that ended since.
            (Next::Take, Err(NotWritten::Refused(DraftError::NothingToSend)))
                if self.to.is_none() =>
            {
                (Some(self.told()), Some(CannotSend::NoWorkspace))
            }
            (Next::Take, Err(NotWritten::Refused(DraftError::NothingToSend))) => (Some(self), None),
            (Next::Take, Err(NotWritten::Refused(DraftError::OnlyKeep))) => {
                if self.so_far == SoFar::Nothing {
                    self.so_far = SoFar::OnlyKeep;
                }
                (Some(self), None)
            }
            (Next::Take, Err(why)) => {
                // Without an answer the next change would have none either.
                let goes_on = matches!(why, NotWritten::Refused(_));
                let told = goes_on.then(|| self.told());
                (told, Some(CannotSend::NotTaken { why }))
            }
            (Next::Mail { sending, since }, Ok(Wrote::Mailed(mailed))) => {
                let (how, refused) = match mailed {
                    Mailed::Sent { message, .. } => {
                        let message = Some(message);
                        (SendingEnded::Sent { message }, None)
                    }
                    Mailed::Damaged => (SendingEnded::Sent { message: None }, None),
                    Mailed::Refused { reason } => (SendingEnded::Refused, Some(reason)),
                    Mailed::NotKnown { reason } => {
                        return (None, Some(CannotSend::MayBeSent { reason }));
                    }
                };
                let end = Next::End {
                    sending,
                    since,
                    how,
                    refused,
                };
                (self.then(end), None)
            }
            // Another window ended it when nothing is on its way with that request any more.
            (
                Next::End { since, refused, .. },
                Ok(Wrote::Ended(_)) | Err(NotWritten::Refused(DraftError::NoSuchRequest { .. })),
            ) => match (since, refused) {
                // What I wrote since is not sent yet, and goes with what was refused.
                (Since::Before, _) => (self.then(Next::Take), None),
                (Since::Now, None) => (Some(self), None),
                (Since::Now, Some(reason)) => (Some(self), Some(CannotSend::Refused { reason })),
            },
            (Next::End { .. }, Err(why)) => (None, Some(CannotSend::NotEnded { why })),
            (Next::Mail { .. } | Next::Leave, Err(why)) => {
                let reason = crate::words::not_written(&why);
                (None, Some(CannotSend::MayBeSent { reason }))
            }
            // An answer to something else says nothing of how it goes on.
            (Next::Take | Next::Mail { .. } | Next::End { .. } | Next::Leave, Ok(_)) => {
                (None, None)
            }
        }
    }
}
