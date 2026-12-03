//! What the window says in words: how its stream stands, how current each source is, when, and what a diff is
//! headed by.
//!
//! A moment is written in the zone of the offset that is handed in: the window knows the zone, and this does not.

use chrono::{DateTime, FixedOffset};
use komrade_hq_state::{
    ChangeView, ChecksView, Connection, FileStatus, HunkView, LineRange, StackView,
};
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

/// What the window says where the files of the selected row would be, when it has none to show: a line, and a
/// quieter one under it. Nothing while it shows files.
pub fn no_files(change: &ChangeView) -> Option<(&'static str, &'static str)> {
    match change {
        ChangeView::Files(_) => None,
        ChangeView::NoSelection => Some(("Nothing selected", "J and K move through the inbox.")),
        ChangeView::NoPullRequest => Some((
            "No pull request",
            "This row has no pull request, so there is no change to show.",
        )),
        ChangeView::Waiting => Some((
            "No diff yet",
            "Review does not say yet what a change does to its files.",
        )),
        ChangeView::Unreadable => Some(("No diff", "What review said of this change is no patch.")),
    }
}

/// How many files a change has: `1 file`, `14 files`.
pub fn files(count: usize) -> String {
    match count {
        1 => "1 file".to_owned(),
        count => format!("{count} files"),
    }
}

/// How many lines are added: `+86`.
pub fn added(lines: u32) -> String {
    format!("+{lines}")
}

/// How many lines are removed: `−12`.
pub fn removed(lines: u32) -> String {
    format!("−{lines}")
}

/// What became of a file, for one that is not where and what it was: `new`, `deleted`, `moved from src/a.rs`.
pub fn file_status(status: &FileStatus) -> Option<String> {
    match status {
        FileStatus::Modified => None,
        FileStatus::Added => Some("new".to_owned()),
        FileStatus::Deleted => Some("deleted".to_owned()),
        FileStatus::Renamed { from } => Some(format!("moved from {from}")),
        FileStatus::Copied { from } => Some(format!("copied from {from}")),
    }
}

/// The header of a hunk in one column, as a patch writes it: `@@ -38,14 +38,32 @@ impl Stream`.
pub fn hunk(hunk: &HunkView) -> String {
    let (old, new) = (lines(hunk.old), lines(hunk.new));
    in_section(format!("@@ -{old} +{new} @@"), &hunk.section)
}

/// The header of a hunk over its old side, in two columns: `@@ -38,14 @@`.
pub fn hunk_old(hunk: &HunkView) -> String {
    format!("@@ -{} @@", lines(hunk.old))
}

/// The header of a hunk over its new side, in two columns: `@@ +38,32 @@ impl Stream`.
pub fn hunk_new(hunk: &HunkView) -> String {
    in_section(format!("@@ +{} @@", lines(hunk.new)), &hunk.section)
}

fn lines(range: LineRange) -> String {
    format!("{},{}", range.start, range.count)
}

fn in_section(header: String, section: &str) -> String {
    if section.is_empty() {
        header
    } else {
        format!("{header} {section}")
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
    fn the_header_of_a_hunk_is_written_as_a_patch_writes_it_and_once_for_each_side() {
        let in_a_function = HunkView {
            old: LineRange {
                start: 38,
                count: 14,
            },
            new: LineRange {
                start: 38,
                count: 32,
            },
            section: "impl Stream".to_owned(),
            rows: Vec::new(),
        };

        assert_eq!(hunk(&in_a_function), "@@ -38,14 +38,32 @@ impl Stream");
        assert_eq!(hunk_old(&in_a_function), "@@ -38,14 @@");
        assert_eq!(hunk_new(&in_a_function), "@@ +38,32 @@ impl Stream");
    }

    #[test]
    fn the_header_of_a_hunk_that_is_in_nothing_ends_at_its_ranges() {
        let at_the_top = HunkView {
            old: LineRange { start: 1, count: 6 },
            new: LineRange { start: 1, count: 7 },
            section: String::new(),
            rows: Vec::new(),
        };

        assert_eq!(hunk(&at_the_top), "@@ -1,6 +1,7 @@");
        assert_eq!(hunk_new(&at_the_top), "@@ +1,7 @@");
    }

    #[test]
    fn files_and_their_lines_are_counted() {
        assert_eq!(files(1), "1 file");
        assert_eq!(files(14), "14 files");
        assert_eq!(added(86), "+86");
        assert_eq!(removed(12), "−12");
    }

    #[test]
    fn a_file_says_what_became_of_it_unless_it_is_where_and_what_it_was() {
        let from = || "src/hello.rs".to_owned();

        assert_eq!(file_status(&FileStatus::Modified), None);
        assert_eq!(file_status(&FileStatus::Added).as_deref(), Some("new"));
        assert_eq!(
            file_status(&FileStatus::Deleted).as_deref(),
            Some("deleted")
        );
        assert_eq!(
            file_status(&FileStatus::Renamed { from: from() }).as_deref(),
            Some("moved from src/hello.rs")
        );
        assert_eq!(
            file_status(&FileStatus::Copied { from: from() }).as_deref(),
            Some("copied from src/hello.rs")
        );
    }

    #[test]
    fn the_window_says_why_it_shows_no_files() {
        let said = [
            ChangeView::NoSelection,
            ChangeView::NoPullRequest,
            ChangeView::Waiting,
            ChangeView::Unreadable,
        ]
        .map(|change| no_files(&change).map(|(line, _)| line));

        assert_eq!(
            said,
            [
                Some("Nothing selected"),
                Some("No pull request"),
                Some("No diff yet"),
                Some("No diff"),
            ]
        );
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
