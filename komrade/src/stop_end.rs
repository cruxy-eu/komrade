//! When a daemon that was told to stop is gone.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// How long the whole stop of a daemon may take. launchd kills a service that takes twenty seconds, and the process
/// needs a moment of its own.
const STOPS_WITHIN: Duration = Duration::from_secs(17);

/// The one end of everything that still waits once the daemon was told to stop. Each has a limit of its own, and together
/// they would take longer than the daemon has.
#[derive(Debug, Default)]
pub struct StopEnd(OnceLock<Instant>);

impl StopEnd {
    pub fn told_to_stop(&self, now: Instant) {
        self.0.get_or_init(|| now + STOPS_WITHIN);
    }

    /// How much of `limit` there is from `now` on: all of it for a command, which nobody told to stop.
    pub fn left_of(&self, limit: Duration, now: Instant) -> Duration {
        self.0
            .get()
            .map_or(limit, |end| limit.min(end.saturating_duration_since(now)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_whole_until_somebody_said_stop_and_ends_with_the_stop_after_that() {
        let [short, long] = [2, 60].map(Duration::from_secs);
        let (end, now) = (StopEnd::default(), Instant::now());
        assert_eq!(end.left_of(long, now), long);

        end.told_to_stop(now);
        end.told_to_stop(now + short);

        assert_eq!(end.left_of(short, now), short);
        assert_eq!(end.left_of(long, now + short), STOPS_WITHIN - short);
        assert_eq!(end.left_of(short, now + long), Duration::ZERO);
    }
}
