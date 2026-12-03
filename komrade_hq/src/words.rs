//! What the window says in words: how its stream stands, how current each source is, and when.
//!
//! A moment is written in the zone of the offset that is handed in: the window knows the zone, and this does not.

use chrono::{DateTime, FixedOffset};
use komrade_hq_state::{ChecksView, Connection, StackView};
use komrade_review_client::{Concern, ForgeError, Source, SourceStatus, Timestamp};

/// How the stream stands, in a word or two, for the corner of the window.
pub fn connection(connection: Connection) -> &'static str {
    match connection {
        Connection::Live => "Live",
        Connection::Connecting => "Connecting",
        Connection::NoDaemon => "No daemon",
        Connection::NotServed => "Not served",
    }
}

/// What the window says above an inbox that is not live, or nothing while it is.
///
/// `as_of` is when review last said something, and `socket` is where the app looks for its daemon.
pub fn notice(connection: Connection, as_of: Option<&str>, socket: &str) -> Option<String> {
    let why = match connection {
        Connection::Live => return None,
        Connection::Connecting => "Connecting to the daemon.".to_owned(),
        Connection::NoDaemon => {
            format!("No daemon answers on {socket}. Start one with `komrade daemon`.")
        }
        Connection::NotServed => {
            "The daemon does not serve review as this app reads it: the two are of different versions."
                .to_owned()
        }
    };
    Some(match as_of {
        Some(as_of) => format!("{why} The inbox is as of {as_of}."),
        None => why,
    })
}

/// A moment as the window writes it at `now`: the time alone on the day of `now`, and with its day otherwise.
pub fn moment(at: Timestamp, now: Timestamp, zone: FixedOffset) -> String {
    let at: DateTime<FixedOffset> = at.with_timezone(&zone);
    let today = now.with_timezone(&zone).date_naive();
    if at.date_naive() == today {
        at.format("%H:%M").to_string()
    } else {
        at.format("%-d %b %H:%M").to_string()
    }
}

/// One source of the inbox with how current it is: `GitHub · as of 14:02`.
pub fn source(source: &Source, now: Timestamp, zone: FixedOffset) -> String {
    let title = &source.title;
    let at = |at: &Timestamp| moment(*at, now, zone);
    match &source.status {
        SourceStatus::Waiting => format!("{title} · nothing yet"),
        SourceStatus::Current { at: current } => format!("{title} · as of {}", at(current)),
        SourceStatus::Old { since, error } => {
            let since = at(since);
            match error {
                ForgeError::NotSignedIn => format!("{title} · not signed in since {since}"),
                ForgeError::AskedToWait { until } => {
                    format!("{title} · asked to wait until {}", at(until))
                }
                ForgeError::Unreachable { reason } => {
                    format!("{title} · unreachable since {since}: {reason}")
                }
            }
        }
    }
}

/// Whether what a source said is old.
pub fn is_old(source: &Source) -> bool {
    matches!(source.status, SourceStatus::Old { .. })
}

/// The checks of a pull request, counted: `8/8`.
pub fn checks(checks: ChecksView) -> String {
    format!("{}/{}", checks.passed, checks.total)
}

/// The place of a branch in its stack: `1/4`.
pub fn stack(stack: StackView) -> String {
    format!("{}/{}", stack.position, stack.size)
}

/// Why a pull request concerns me.
pub fn concern(concern: Concern) -> &'static str {
    match concern {
        Concern::OpenedByMe => "opened by me",
        Concern::AsksMyReview => "asks my review",
    }
}

#[cfg(test)]
mod tests {
    use komrade_hq_state::ChecksMark;

    use super::*;

    const SOCKET: &str = "/run/komrade/daemon.sock";

    fn at(moment: &str) -> Timestamp {
        moment.parse().unwrap()
    }

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    fn forge(status: SourceStatus) -> Source {
        Source {
            id: "forge.example".to_owned(),
            title: "A forge".to_owned(),
            status,
        }
    }

    #[test]
    fn a_moment_of_today_is_its_time_and_one_of_another_day_has_its_day() {
        let now = at("2026-01-02T12:00:00Z");

        assert_eq!(moment(at("2026-01-02T09:05:00Z"), now, utc()), "09:05");
        assert_eq!(
            moment(at("2026-01-01T09:05:00Z"), now, utc()),
            "1 Jan 09:05"
        );
    }

    #[test]
    fn a_moment_is_written_in_the_zone_that_is_handed_in() {
        let two_hours_east = FixedOffset::east_opt(2 * 60 * 60).unwrap();
        let late = at("2026-01-01T23:30:00Z");

        assert_eq!(moment(late, late, two_hours_east), "01:30");
        assert_eq!(
            moment(late, at("2026-01-01T12:00:00Z"), two_hours_east),
            "2 Jan 01:30",
            "it is the next day there, and not yet at the moment of now"
        );
    }

    #[test]
    fn a_source_says_how_current_it_is() {
        let now = at("2026-01-02T12:00:00Z");
        let nine = at("2026-01-02T09:00:00Z");
        let line = |status| source(&forge(status), now, utc());

        assert_eq!(line(SourceStatus::Waiting), "A forge · nothing yet");
        assert_eq!(
            line(SourceStatus::Current { at: nine }),
            "A forge · as of 09:00"
        );
        assert_eq!(
            line(SourceStatus::Old {
                since: nine,
                error: ForgeError::NotSignedIn,
            }),
            "A forge · not signed in since 09:00"
        );
        assert_eq!(
            line(SourceStatus::Old {
                since: nine,
                error: ForgeError::AskedToWait {
                    until: at("2026-01-02T12:30:00Z"),
                },
            }),
            "A forge · asked to wait until 12:30"
        );
        assert_eq!(
            line(SourceStatus::Old {
                since: nine,
                error: ForgeError::Unreachable {
                    reason: "timed out".to_owned(),
                },
            }),
            "A forge · unreachable since 09:00: timed out"
        );
    }

    #[test]
    fn only_a_source_that_cannot_be_asked_is_old() {
        let nine = at("2026-01-02T09:00:00Z");

        assert!(!is_old(&forge(SourceStatus::Waiting)));
        assert!(!is_old(&forge(SourceStatus::Current { at: nine })));
        assert!(is_old(&forge(SourceStatus::Old {
            since: nine,
            error: ForgeError::NotSignedIn,
        })));
    }

    #[test]
    fn a_live_inbox_has_no_notice_and_any_other_says_why_and_how_old_it_is() {
        assert_eq!(notice(Connection::Live, Some("09:00"), SOCKET), None);
        assert_eq!(
            notice(Connection::Connecting, None, SOCKET).as_deref(),
            Some("Connecting to the daemon.")
        );
        assert_eq!(
            notice(Connection::NoDaemon, Some("09:00"), SOCKET).as_deref(),
            Some(
                "No daemon answers on /run/komrade/daemon.sock. Start one with `komrade daemon`. \
                 The inbox is as of 09:00."
            )
        );
        assert_eq!(
            notice(Connection::NotServed, None, SOCKET).as_deref(),
            Some(
                "The daemon does not serve review as this app reads it: the two are of different versions."
            )
        );
    }

    #[test]
    fn the_stream_is_named_in_a_word_or_two() {
        let named = [
            Connection::Live,
            Connection::Connecting,
            Connection::NoDaemon,
            Connection::NotServed,
        ]
        .map(connection);

        assert_eq!(named, ["Live", "Connecting", "No daemon", "Not served"]);
    }

    #[test]
    fn a_place_in_a_stack_is_written_as_its_position_of_the_size() {
        let second_of_four = StackView {
            position: 2,
            size: 4,
        };

        assert_eq!(stack(second_of_four), "2/4");
    }

    #[test]
    fn checks_are_counted_and_a_concern_is_named() {
        let counted = ChecksView {
            mark: ChecksMark::Running,
            passed: 3,
            total: 4,
        };

        assert_eq!(checks(counted), "3/4");
        assert_eq!(concern(Concern::OpenedByMe), "opened by me");
        assert_eq!(concern(Concern::AsksMyReview), "asks my review");
    }
}
