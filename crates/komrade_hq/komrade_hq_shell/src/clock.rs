use chrono::FixedOffset;

use crate::{Timestamp, words};

/// What time it is where the window is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub now: Timestamp,
    /// The zone in which the window writes a moment.
    pub zone: FixedOffset,
}

impl Clock {
    /// The moment `at` as the window [writes it](words::moment) now.
    pub fn moment(self, at: Timestamp) -> String {
        words::moment(at, self.now, self.zone)
    }
}
