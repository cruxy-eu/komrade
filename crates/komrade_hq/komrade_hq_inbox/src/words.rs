//! What the view of the inbox says in words: how current each source is, the checks and the stack of a row,
//! why a pull request concerns me, what is new on an unread row, and the values of Display options.
//!
//! A moment is written in the zone of the offset that is handed in: the window knows the zone, and this does not.

use chrono::FixedOffset;
use komrade_hq_shell::words::moment;
use komrade_hq_shell::{Timestamp, UnreadCounts};
use komrade_review_api::{Concern, ForgeError, Source, SourceStatus};

use crate::adopting::{AdoptionNotice, AdoptionSays};
use crate::arrange::{ChangedIn, Show};
use crate::tiles::Under;
use crate::view::{ChecksView, LeftOut, NotAdoptedView, StackView, UnderView};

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

/// How a tile came to be under another: `on login`, `from login`.
pub fn under(under: &UnderView) -> String {
    let how = match under.how {
        Under::StackedOn => "on",
        Under::Below => "under",
        Under::StartedFrom => "from",
    };
    format!("{how} {}", under.of)
}

/// The line of a factory that its worktrees are behind that are not adopted: `96 not adopted`, and
/// `96 not adopted · adopting 0.19/fix_retry…` while one of them is.
pub fn not_adopted(line: &NotAdoptedView) -> String {
    let adopting = match line.adopting.as_slice() {
        [] => String::new(),
        [one] => format!(" · adopting {one}…"),
        several => format!(" · adopting {}…", several.len()),
    };
    format!("{} not adopted{adopting}", line.worktrees)
}

/// What is said of an adoption that was refused, or that has a warning.
pub fn adoption(notice: &AdoptionNotice) -> String {
    let worktree = &notice.worktree;
    match &notice.says {
        AdoptionSays::Refused { reason } => format!("{worktree} was not adopted: {reason}"),
        AdoptionSays::Warned { warning } => format!("{worktree} is adopted, but: {warning}"),
    }
}

/// Why a pull request concerns me.
pub fn concern(concern: Concern) -> &'static str {
    match concern {
        Concern::OpenedByMe => "opened by me",
        Concern::AsksMyReview => "asks my review",
    }
}

/// A value of the line "Unread counts" of Display options.
pub fn unread_counts(counts: UnreadCounts) -> &'static str {
    match counts {
        UnreadCounts::Pushed => "What is pushed",
        UnreadCounts::Here => "What is here",
    }
}

/// A value of the line "Show" of Display options.
pub fn show(show: Show) -> &'static str {
    match show {
        Show::Everything => "Everything",
        Show::WithPullRequest => "Only with a pull request",
    }
}

/// How many commits are new since I read a change, beside its dot.
pub fn new_commits(new: u32) -> String {
    format!("{new} new")
}

/// A value of the line "Changed in" of Display options.
pub fn changed_in(changed_in: ChangedIn) -> &'static str {
    match changed_in {
        ChangedIn::LastDay => "The last day",
        ChangedIn::LastWeek => "The last week",
        ChangedIn::LastMonth => "The last month",
        ChangedIn::AnyTime => "Any time",
    }
}

/// The last line of the list: `17 not shown: no change in the last week · 4 unread`.
pub fn left_out(left_out: LeftOut) -> String {
    let window = changed_in(left_out.changed_in).to_lowercase();
    let unread = match left_out.unread {
        0 => String::new(),
        unread => format!(" · {unread} unread"),
    };
    format!(
        "{} not shown: no change in {window}{unread}",
        left_out.items
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::ChecksMark;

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
    fn a_line_names_the_worktree_that_is_being_adopted_and_counts_several() {
        let line = |adopting: &[&str]| {
            not_adopted(&NotAdoptedView {
                worktrees: 96,
                dot: None,
                adopting: adopting.iter().map(ToString::to_string).collect(),
                by_key: true,
            })
        };

        assert_eq!(line(&[]), "96 not adopted");
        assert_eq!(
            line(&["0.19/fix_retry"]),
            "96 not adopted · adopting 0.19/fix_retry…"
        );
        assert_eq!(line(&["one", "two"]), "96 not adopted · adopting 2…");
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

    #[test]
    fn the_last_line_says_how_many_items_are_not_shown_why_and_how_many_of_them_are_unread() {
        let left_out = LeftOut {
            items: 17,
            unread: 4,
            changed_in: ChangedIn::LastWeek,
            selected: false,
        };

        assert_eq!(
            super::left_out(left_out),
            "17 not shown: no change in the last week · 4 unread"
        );
        assert_eq!(
            super::left_out(LeftOut {
                unread: 0,
                ..left_out
            }),
            "17 not shown: no change in the last week"
        );
    }
}
