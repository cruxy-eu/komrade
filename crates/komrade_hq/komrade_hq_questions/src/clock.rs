//! How long ago something was, by a clock that may be set back.

use chrono::TimeDelta;
use komrade_hq_shell::Timestamp;

/// Whether `span` is over since then. A clock that was set back holds nothing for longer than it should.
pub(crate) fn is_over(since: Timestamp, span: TimeDelta, now: Timestamp) -> bool {
    now < since || now >= since + span
}
