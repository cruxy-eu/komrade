//! Whether the follower of one live stream still answers.
//!
//! The module decides and never waits: whoever serves the stream tells it what happened and when,
//! and waits itself for the moment that it names.
//! A moment is the time since the stream opened.

use std::time::Duration;

use crate::configuration::PingInterval;

/// Whether the follower of one live stream still answers.
///
/// A connection can go silent without closing: the network of its client dropped, or its laptop sleeps.
/// So the server pings the follower at an interval, and a follower that is there answers every ping.
/// A follower that sent nothing between one ping and the next, and is not seen reading either, has gone silent,
/// and so has one that takes no message for as long as an interval.
/// A follower that the server itself holds back cannot be heard, and is not taken for silent.
#[derive(Debug)]
pub(crate) struct Liveness {
    interval: Duration,
    next_ping: Duration,
    /// When the server pinged the follower last. `None` before the first ping.
    pinged_at: Option<Duration>,
    /// When the follower sent something last, or when its stream opened.
    heard_at: Duration,
    /// Whether the server reads nothing from the follower now, because something else has to take what it sent first.
    held_back: bool,
}

/// What the server does when a ping is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PingDue {
    /// The follower answered the ping before, or this is the first one: it gets a ping.
    Ping,
    /// The follower sent nothing since the ping before: it has gone silent.
    Silent,
}

impl Liveness {
    /// The liveness of a follower whose stream opens now, at no time at all.
    pub(crate) fn new(interval: PingInterval) -> Self {
        Self {
            interval: interval.span(),
            next_ping: interval.span(),
            pinged_at: None,
            heard_at: Duration::ZERO,
            held_back: false,
        }
    }

    /// When the next ping is due: an interval after the one before, or after the stream opened.
    pub(crate) const fn next_ping(&self) -> Duration {
        self.next_ping
    }

    /// The follower sent something at `now`: the answer to a ping, or anything else.
    /// The server reads on from here.
    pub(crate) const fn heard(&mut self, now: Duration) {
        self.heard_at = now;
        self.held_back = false;
    }

    /// The follower read at `now`: it made room for a frame that had to wait for that.
    /// The answer to a ping comes late from one that reads slowly, because the ping waits behind what was sent before.
    pub(crate) const fn read(&mut self, now: Duration) {
        self.heard_at = now;
    }

    /// The server reads nothing more from the follower until it [heard](Self::heard) it again.
    pub(crate) const fn hold_back(&mut self) {
        self.held_back = true;
    }

    /// A ping is due, and the server gets to it at `now`.
    pub(crate) fn due(&mut self, now: Duration) -> PingDue {
        let unanswered = self
            .pinged_at
            .is_some_and(|pinged_at| self.heard_at < pinged_at);
        if unanswered && !self.held_back {
            return PingDue::Silent;
        }
        self.pinged_at = Some(now);
        self.next_ping = now + self.interval;
        PingDue::Ping
    }

    /// How long a follower that is there takes at most to take a message.
    pub(crate) const fn taking_time(&self) -> Duration {
        self.interval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL: Duration = Duration::from_secs(15);

    fn liveness() -> Liveness {
        Liveness::new(PingInterval::new(INTERVAL).expect("an interval"))
    }

    #[test]
    fn a_follower_that_answers_every_ping_gets_the_next_one() {
        let mut liveness = liveness();
        let first = INTERVAL;
        assert_eq!(liveness.next_ping(), first);

        assert_eq!(liveness.due(first), PingDue::Ping);
        assert_eq!(liveness.next_ping(), first + INTERVAL);
        liveness.heard(first);

        assert_eq!(liveness.due(first + INTERVAL), PingDue::Ping);
    }

    #[test]
    fn a_follower_that_sends_nothing_between_two_pings_has_gone_silent() {
        let mut liveness = liveness();
        let first = INTERVAL;
        assert_eq!(liveness.due(first), PingDue::Ping);

        assert_eq!(liveness.due(first + INTERVAL), PingDue::Silent);
    }

    #[test]
    fn anything_that_a_follower_sends_says_that_it_is_there() {
        let mut liveness = liveness();
        let first = INTERVAL;
        assert_eq!(liveness.due(first), PingDue::Ping);

        liveness.heard(first + INTERVAL / 2);

        assert_eq!(liveness.due(first + INTERVAL), PingDue::Ping);
    }

    #[test]
    fn a_follower_that_is_held_back_is_not_silent_until_the_server_reads_on() {
        let mut liveness = liveness();
        let first = INTERVAL;
        liveness.hold_back();
        assert_eq!(liveness.due(first), PingDue::Ping);
        assert_eq!(liveness.due(first + INTERVAL), PingDue::Ping);

        liveness.heard(first + INTERVAL);

        assert_eq!(liveness.due(first + INTERVAL * 2), PingDue::Ping);
        assert_eq!(liveness.due(first + INTERVAL * 3), PingDue::Silent);
    }

    #[test]
    fn a_follower_that_reads_slowly_is_there_before_it_answers_a_ping() {
        let mut liveness = liveness();
        let first = INTERVAL;
        assert_eq!(liveness.due(first), PingDue::Ping);

        liveness.read(first + INTERVAL / 2);

        assert_eq!(liveness.due(first + INTERVAL), PingDue::Ping);
        assert_eq!(liveness.due(first + INTERVAL * 2), PingDue::Silent);
    }

    #[test]
    fn a_follower_that_reads_while_it_is_held_back_stays_held_back() {
        let mut liveness = liveness();
        let first = INTERVAL;
        liveness.hold_back();
        assert_eq!(liveness.due(first), PingDue::Ping);

        liveness.read(first);

        assert_eq!(liveness.due(first + INTERVAL), PingDue::Ping);
        assert_eq!(liveness.due(first + INTERVAL * 2), PingDue::Ping);
    }
}
