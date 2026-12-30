//! What the window says of a stream in words, and how it writes a moment.
//!
//! A moment is written in the zone of the offset that is handed in: the window knows the zone, and this does not.

use chrono::{DateTime, FixedOffset};
use komrade_agents::AgentCli;
use komrade_kernel::{SessionAddress, WorkspaceAddress};
use komrade_walkie_talkie_api::Reaches;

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
            format!("No daemon answers on {socket}. Start one with `komrade daemon`.")
        }
        Connection::NotServed => {
            "The daemon does not serve review as this app reads it: the two are of different versions."
                .to_owned()
        }
        Connection::NotKnown => {
            "The daemon does not know what the app asked to follow.".to_owned()
        }
    };
    Some(match as_of {
        Some(as_of) => format!("{why} The inbox is as of {as_of}."),
        None => why,
    })
}

/// Why an agent recommends none of its answers.
pub fn recommends_nothing(why: &str) -> String {
    format!("It recommends nothing: {}", on_one_line(why))
}

fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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

/// What a toast is called about something that I sent, and that nobody reads now: [`nobody_reads`] says why.
pub const NOBODY_READS: &str = "No agent reads it now";

/// Why nobody reads now what I sent. Nothing when somebody does, or when it is not known.
pub fn nobody_reads(reaches: &Reaches) -> Option<String> {
    match reaches {
        Reaches::Me | Reaches::Session { .. } | Reaches::NotKnown | Reaches::Unknown => None,
        Reaches::NoAgent { session } => Some(no_agent_runs_in(Some(session))),
        Reaches::SessionWithoutAddress { session } => Some(format!(
            "{session} has no address now. It waits until that session has one again."
        )),
        Reaches::NobodyYet => Some(
            "No main session is known in that workspace. It waits until there is one.".to_owned(),
        ),
        Reaches::SessionEnded { session } => Some(format!("{session} ended.")),
        Reaches::WorkspaceEnded => Some("That workspace ended.".to_owned()),
    }
}

/// The same of `session`, in which no agent runs, or of one without an address. One that I started by hand is unknown to
/// komrade.
pub fn no_agent_runs_in(session: Option<&SessionAddress>) -> String {
    let session = session.map_or_else(|| "its session".to_owned(), ToString::to_string);
    format!("No agent of komrade runs in {session}. It waits for one that starts there.")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOCKET: &str = "/run/komrade/daemon.sock";

    fn at(moment: &str) -> Timestamp {
        moment.parse().unwrap()
    }

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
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
    fn only_a_message_that_nobody_reads_now_has_something_to_say() {
        let session = || "claude@kp/api".parse().unwrap();
        for reaches in [
            Reaches::Me,
            Reaches::Session { session: session() },
            Reaches::NotKnown,
            Reaches::Unknown,
        ] {
            assert_eq!(nobody_reads(&reaches), None, "{reaches:?}");
        }
        assert_eq!(
            nobody_reads(&Reaches::NoAgent { session: session() }).as_deref(),
            Some("No agent of komrade runs in claude@kp/api. It waits for one that starts there.")
        );
        for reaches in [
            Reaches::SessionWithoutAddress { session: session() },
            Reaches::NobodyYet,
            Reaches::SessionEnded { session: session() },
            Reaches::WorkspaceEnded,
        ] {
            assert!(nobody_reads(&reaches).is_some(), "{reaches:?}");
        }
    }
}
