//! What the window says of a stream in words, and how it writes a moment.
//!
//! A moment is written in the zone that is handed in: the window knows the zone, and this does not.

use komrade_agents::AgentCli;
use komrade_kernel::WorkspaceAddress;

use crate::clock::Zone;
use crate::shell::{Connection, Timestamp};
use crate::tabs::{Failure, NewSession, SessionName, SessionStart};
use crate::toasts::{Toast, ToastSubject, ToastTone};

/// What the window says above an inbox that is not live, or nothing while it is.
///
/// `as_of` is when its stream last said something, and `socket` is where the app looks for its daemon.
pub fn notice(connection: Connection, as_of: Option<&str>, socket: &str) -> Option<String> {
    let why = match connection {
        Connection::Live => return None,
        Connection::Connecting => "Connecting to the daemon.".to_owned(),
        Connection::NoDaemon => {
            format!(
                "No daemon answers on {socket}. `komrade daemon install` runs one as a service."
            )
        }
        Connection::NotServed => {
            "The daemon does not serve review as this app reads it: the two are of different versions."
                .to_owned()
        }
        Connection::NotKnown => {
            "The daemon does not know what the app asked to follow.".to_owned()
        }
        Connection::TooLarge => {
            "The inbox is not followed: the daemon says more of it at once than this app takes. A refresh tries again."
                .to_owned()
        }
    };
    Some(match as_of {
        Some(as_of) => format!("{why} The inbox is as of {as_of}."),
        None => why,
    })
}

/// When a forge that asks to wait is asked again: when I refresh or come back to the window, and never by the clock.
pub const ASKED_AFTER_THE_WAIT: &str = "A refresh after that asks it again.";

/// Why an agent recommends none of its answers.
pub fn recommends_nothing(why: &str) -> String {
    format!("It recommends nothing: {}", on_one_line(why))
}

fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A moment as the window writes it at `now`: the time alone on the day of `now`, and with its day otherwise.
pub fn moment(at: Timestamp, now: Timestamp, zone: Zone) -> String {
    let at = zone.at(at);
    let today = zone.at(now).date_naive();
    if at.date_naive() == today {
        at.format("%H:%M").to_string()
    } else {
        at.format("%-d %b %H:%M").to_string()
    }
}

/// The day of `at` as a heading says it at `now`, with `earlier` for one before yesterday, which was so many days ago.
pub fn day(at: Timestamp, now: Timestamp, zone: Zone, earlier: impl Fn(i64) -> String) -> String {
    match zone.days_ago(at, now) {
        ..=0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        days => earlier(days),
    }
}

pub(crate) const NO_ROOM_FOR_A_PANE: &str = "No room for another pane";

pub(crate) fn no_session(start: &SessionStart, failure: Failure) -> Toast {
    let workspace = &start.workspace;
    let what = match start.runs {
        NewSession::Claude => "Claude",
        NewSession::Shell => "a shell",
    };
    let (title, reason) = match failure {
        Failure::NotDone { reason } => (no_start(start), reason),
        Failure::NotKnown { reason } => (
            format!("It is not known whether {what} started in {workspace}"),
            and_then(
                &reason,
                "Look at its sessions before you start another one.",
            ),
        ),
    };
    failed(about(start), title, reason)
}

/// The session of `start` is there, and its agent is not.
pub(crate) fn no_agent(start: &SessionStart, reason: &str) -> Toast {
    let by_hand = AgentCli::Claude.by_hand();
    let then = format!("Its session is there with a plain shell. {by_hand}");
    failed(about(start), no_start(start), and_then(reason, &then))
}

fn no_start(start: &SessionStart) -> String {
    let what = match start.runs {
        NewSession::Claude => "Claude",
        NewSession::Shell => "A shell",
    };
    format!("{what} did not start in {}", start.workspace)
}

fn about(start: &SessionStart) -> String {
    format!("start:{}", start.workspace)
}

pub(crate) fn did_not_end(session: &SessionName, failure: Failure) -> Toast {
    let name = &session.name;
    let (title, reason) = match failure {
        Failure::NotDone { reason } => (format!("{name} did not end"), reason),
        Failure::NotKnown { reason } => (
            format!("It is not known whether {name} ended"),
            and_then(&reason, "It has its tab for as long as it is there."),
        ),
    };
    failed(format!("end:{}", session.id), title, reason)
}

pub(crate) fn not_in_my_terminal(session: &SessionName, failure: Failure) -> Toast {
    let name = &session.name;
    let (title, reason) = match failure {
        Failure::NotDone { reason } => (format!("{name} did not open in your terminal"), reason),
        Failure::NotKnown { reason } => (
            format!("It is not known whether {name} opened in your terminal"),
            reason,
        ),
    };
    failed(format!("terminal:{}", session.id), title, reason)
}

/// What I changed in the panes of `workspace` is not kept.
pub(crate) fn not_laid_out(workspace: &WorkspaceAddress, failure: Failure) -> Toast {
    let (title, reason) = match failure {
        Failure::NotDone { reason } => (
            format!("The tabs of {workspace} are not kept as you left them"),
            reason,
        ),
        Failure::NotKnown { reason } => (
            format!("It is not known whether the tabs of {workspace} are kept as you left them"),
            reason,
        ),
    };
    failed(format!("layout:{workspace}"), title, reason)
}

/// What names the toast that says that the kept layouts were not read.
pub(crate) fn layouts() -> ToastSubject {
    ToastSubject::new("layouts".to_owned())
}

/// The daemon could not read the layouts that it kept.
pub(crate) fn layouts_not_read(reason: &str) -> Toast {
    Toast {
        about: layouts(),
        tone: ToastTone::Failed,
        title: "How your tabs were laid out could not be read".to_owned(),
        reason: and_then(
            reason,
            "It is tried again when you change something in the panes.",
        ),
        button: None,
    }
}

/// `reason`, with what to do about it after it.
fn and_then(reason: &str, what_to_do: &str) -> String {
    format!("{}. {what_to_do}", reason.trim_end_matches('.'))
}

fn failed(about: String, title: String, reason: String) -> Toast {
    Toast {
        about: ToastSubject::new(about),
        tone: ToastTone::Failed,
        title,
        reason,
        button: None,
    }
}

pub(crate) fn opened_in_my_terminal(session: &SessionName) -> String {
    format!("Opened {} in your terminal", session.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOCKET: &str = "/run/komrade/daemon.sock";

    fn at(moment: &str) -> Timestamp {
        moment.parse().unwrap()
    }

    fn utc() -> Zone {
        Zone::new(|_| chrono::FixedOffset::east_opt(0).unwrap())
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
        let two_hours_east = Zone::new(|_| chrono::FixedOffset::east_opt(2 * 60 * 60).unwrap());
        let late = at("2026-01-01T23:30:00Z");

        assert_eq!(moment(late, late, two_hours_east), "01:30");
        assert_eq!(
            moment(late, at("2026-01-01T12:00:00Z"), two_hours_east),
            "2 Jan 01:30",
            "it is the next day there, and not yet at the moment of now"
        );
    }

    #[test]
    fn a_moment_from_before_the_clocks_changed_is_written_as_they_showed_it_then() {
        let brussels = Zone::new(|moment| {
            let is_summer = moment < "2026-10-25T01:00:00Z".parse::<Timestamp>().unwrap();
            chrono::FixedOffset::east_opt(if is_summer { 7200 } else { 3600 }).unwrap()
        });
        let now = at("2026-10-26T09:00:00Z");
        let of = |moment| self::moment(at(moment), now, brussels);

        assert_eq!(of("2026-10-24T12:00:00Z"), "24 Oct 14:00");
        assert_eq!(of("2026-10-26T08:00:00Z"), "09:00");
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
                "No daemon answers on /run/komrade/daemon.sock. `komrade daemon install` runs one as a service. \
                 The inbox is as of 09:00."
            )
        );
        assert_eq!(
            notice(Connection::NotServed, None, SOCKET).as_deref(),
            Some(
                "The daemon does not serve review as this app reads it: the two are of different versions."
            )
        );
        assert_eq!(
            notice(Connection::TooLarge, Some("09:00"), SOCKET).as_deref(),
            Some(
                "The inbox is not followed: the daemon says more of it at once than this app takes. \
                 A refresh tries again. The inbox is as of 09:00."
            )
        );
    }
}
