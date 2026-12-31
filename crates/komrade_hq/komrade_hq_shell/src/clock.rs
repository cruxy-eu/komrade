use chrono::{DateTime, FixedOffset};

use crate::{Timestamp, words};

/// What time it is where the window is drawn.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    pub now: Timestamp,
    /// The zone in which the window writes a moment.
    pub zone: Zone,
}

impl Clock {
    /// The moment `at` as the window [writes it](words::moment) now.
    pub fn moment(self, at: Timestamp) -> String {
        words::moment(at, self.now, self.zone)
    }
}

/// How far the clocks of a place are from UTC at each moment. Where they change twice a year, a moment of last month may be
/// written with another offset than one of today.
#[derive(Debug, Clone, Copy)]
pub struct Zone {
    offset_at: fn(Timestamp) -> FixedOffset,
}

impl Zone {
    /// The zone in which `offset_at` is the offset of a moment. The window knows it, and this does not.
    pub fn new(offset_at: fn(Timestamp) -> FixedOffset) -> Self {
        Self { offset_at }
    }

    /// `moment` as the clocks there showed it then.
    pub fn at(self, moment: Timestamp) -> DateTime<FixedOffset> {
        moment.with_timezone(&(self.offset_at)(moment))
    }

    /// How many days before the one of `now` the day of `moment` was there.
    pub fn days_ago(self, moment: Timestamp, now: Timestamp) -> i64 {
        let day = |moment| self.at(moment).date_naive();
        (day(now) - day(moment)).num_days()
    }
}
