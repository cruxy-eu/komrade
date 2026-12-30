//! What the ring of the stamps is about, and how it goes along with that.

use komrade_hq_shell::ChangeRef;
use komrade_review_api::Stands;

use super::{MovedBy, Stamping};
use crate::list::ListAt;
use crate::ring::{Comes, Opens, Ring, RingInput};
use crate::selection::Selection;
use crate::state::ChangeCommand;

/// The ring of the stamps, and what it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RingAt {
    pub(super) ring: Ring,
    about: RingAbout,
}

/// What the ring is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RingAbout {
    /// What I selected, or the marked line.
    Code(Selection),
    /// A row of the list.
    Thread { change: ChangeRef, thread: u32 },
}

impl Stamping {
    pub(crate) fn has_a_ring(&self) -> bool {
        self.ring.is_some()
    }

    /// Opens the ring about `about`.
    pub(crate) fn open_ring(&mut self, opens: Opens, about: RingAbout) {
        self.ring = Some(RingAt {
            ring: Ring::new(opens),
            about,
        });
    }

    /// Closes the ring, and does nothing.
    pub(crate) fn close_the_ring(&mut self) {
        self.ring = None;
    }

    /// Goes to the row of `thread` in the list, for a ring about it. One that was sent, or is on its way, has none: its stamp
    /// does not change.
    pub(crate) fn row_for_a_ring(&mut self, change: ChangeRef, thread: u32) -> Option<RingAbout> {
        self.changes_its_stamp(&change, thread).then(|| {
            self.be_at(ListAt::Thread {
                change: change.clone(),
                thread,
            });
            RingAbout::Thread { change, thread }
        })
    }

    fn changes_its_stamp(&self, change: &ChangeRef, thread: u32) -> bool {
        let it = self.thread(change, thread);
        it.is_some_and(|it| it.thread.stands == Stands::NotSent)
    }

    /// Closes the ring, and says which row of the list it was about.
    pub(super) fn row_of_the_ring(&mut self) -> Option<(ChangeRef, u32)> {
        match self.ring.take()?.about {
            RingAbout::Code(_) => None,
            RingAbout::Thread { change, thread } => Some((change, thread)),
        }
    }

    /// Takes in what happened to the ring. The answer is what I chose in it, as its letter does it, and the ring stays until
    /// that is done: it knows what that is about.
    pub(crate) fn in_the_ring(&mut self, input: RingInput) -> Option<ChangeCommand> {
        match self.ring.as_mut()?.ring.handle(input) {
            Comes::Stays => None,
            Comes::Closes => {
                self.ring = None;
                None
            }
            Comes::Chose(chosen) => Some(chosen.command()),
        }
    }

    /// The ring goes along with what it is about, and closes when that ends or is another one. `selection` is what I
    /// selected, while Changes is in front.
    pub(crate) fn follow_the_ring(&mut self, selection: Option<Selection>, moved_by: MovedBy) {
        let Some(RingAt { ring, about }) = self.ring.take() else {
            return;
        };
        let about = match about {
            RingAbout::Code(before) => {
                let stays = |it: &Selection| match moved_by {
                    MovedBy::Me => *it == before,
                    MovedBy::TheFiles => true,
                };
                // The list comes over the code.
                let selection = selection.filter(|_| self.listed.is_none());
                selection.filter(stays).map(RingAbout::Code)
            }
            RingAbout::Thread { change, thread } => {
                let at = ListAt::Thread { change, thread };
                let is_here = self.at_in_the_list() == Some(&at);
                let ListAt::Thread { change, thread } = at else {
                    return;
                };
                let stays = is_here && self.changes_its_stamp(&change, thread);
                stays.then_some(RingAbout::Thread { change, thread })
            }
        };
        self.ring = about.map(|about| RingAt { ring, about });
    }
}
