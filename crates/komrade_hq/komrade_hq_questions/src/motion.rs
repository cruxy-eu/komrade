//! How the question in the Briefing moves: as the next one comes, as it follows the wheel, and as it gives at an end.

use chrono::TimeDelta;
use komrade_hq_shell::Timestamp;

use crate::question::ItemId;
use crate::wheel::Distance;

/// How long a question takes to come. No key and no click answers it before, also where nothing is seen to move.
pub const COMES_IN: TimeDelta = TimeDelta::milliseconds(240);

/// How long the question waits for more of a gesture before it goes back to its place, and how long it takes for that.
const GOES_BACK_AFTER: TimeDelta = TimeDelta::milliseconds(150);
pub const GOES_BACK_IN: TimeDelta = TimeDelta::milliseconds(140);

/// What moves in the Briefing, for the view to draw.
///
/// The `number` is another one for each movement, so the view knows one from the next.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    Still,
    /// The question is so far below its place.
    Follows(Distance),
    GoesBack {
        number: u64,
        from: Distance,
    },
    /// Another question comes in the place of `leaves`, which is none for the silence.
    Comes {
        number: u64,
        leaves: Option<ItemId>,
        from: Side,
        /// How far the one that leaves was from its place.
        followed: Distance,
    },
    /// There is none on this side, so the question gives a little and stays.
    Gives {
        number: u64,
        toward: Side,
        followed: Distance,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Moving {
    motion: Motion,
    /// When the motion is over.
    until: Option<Timestamp>,
    number: u64,
}

impl Moving {
    pub(crate) fn motion(&self) -> &Motion {
        &self.motion
    }

    pub(crate) fn wakes_at(&self) -> Option<Timestamp> {
        self.until
    }

    /// Whether another question is coming in at `now`.
    pub(crate) fn is_coming(&self, now: Timestamp) -> bool {
        matches!(self.motion, Motion::Comes { .. }) && self.until.is_some_and(|at| now < at)
    }

    pub(crate) fn stop(&mut self) {
        self.motion = Motion::Still;
        self.until = None;
    }

    pub(crate) fn follow(&mut self, by: Distance, now: Timestamp) {
        // Not while a question is coming.
        if !self.is_coming(now) {
            self.motion = Motion::Follows(by);
            self.until = Some(now + GOES_BACK_AFTER);
        }
    }

    pub(crate) fn come(&mut self, leaves: Option<ItemId>, from: Side, now: Timestamp) {
        let followed = self.followed();
        let number = self.next_number();
        self.motion = Motion::Comes {
            number,
            leaves,
            from,
            followed,
        };
        self.until = Some(now + COMES_IN);
    }

    pub(crate) fn give(&mut self, toward: Side, now: Timestamp) {
        if !self.is_coming(now) {
            let followed = self.followed();
            let number = self.next_number();
            self.motion = Motion::Gives {
                number,
                toward,
                followed,
            };
            self.until = Some(now + COMES_IN);
        }
    }

    pub(crate) fn time_passed(&mut self, now: Timestamp) {
        if self.until.is_none_or(|at| now < at) {
            return;
        }
        match self.motion {
            Motion::Follows(from) => {
                let number = self.next_number();
                self.motion = Motion::GoesBack { number, from };
                self.until = Some(now + GOES_BACK_IN);
            }
            Motion::Still
            | Motion::GoesBack { .. }
            | Motion::Comes { .. }
            | Motion::Gives { .. } => self.stop(),
        }
    }

    fn followed(&self) -> Distance {
        match self.motion {
            Motion::Follows(by) => by,
            Motion::Still
            | Motion::GoesBack { .. }
            | Motion::Comes { .. }
            | Motion::Gives { .. } => Distance::NONE,
        }
    }

    fn next_number(&mut self) -> u64 {
        self.number += 1;
        self.number
    }
}
