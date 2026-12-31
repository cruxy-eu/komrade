//! What the overview says in words: why there is nothing or nothing new, how the checks stand, and what somebody did.

use chrono::TimeDelta;
use komrade_hq_shell::Connection;
use komrade_hq_shell::words::ASKED_AFTER_THE_WAIT;
use komrade_review_api::{
    CheckState, Checks, ForgeError, ForgeVerdict, Pushed, Shown, StackPlace, Timestamp, WhyNotRead,
};

use crate::options::OverviewLayout;

use super::{ChecksAre, ChecksSaid, Did, Entry, InStack, Notice, PullRequestLine};

/// What is said in place of what the forge says, or over it when it is old: a line, and a quieter one after it.
///
/// `stream` is how the stream of the change stands: while it said nothing, that is why.
pub fn notice(notice: &Notice, stream: Connection) -> (String, String) {
    let (line, under) = match notice {
        Notice::NotSaid => match stream {
            Connection::Live | Connection::Connecting => (
                "Nothing yet",
                "Waiting for review to say what this change is.",
            ),
            Connection::NoDaemon => (
                "No daemon",
                "No daemon answers, so nothing says what this change is.",
            ),
            Connection::NotServed => (
                "Not served",
                "The daemon does not serve a change as this app reads it.",
            ),
            Connection::NotKnown => ("Not known", "Review does not know a change of this branch."),
            Connection::TooLarge => (
                "Too large",
                "The daemon says more of this change at once than this app takes.",
            ),
        },
        Notice::NoPullRequest => (
            "No pull request is known",
            "While its forge does not answer, the end of the list says why.",
        ),
        Notice::NotTold => (
            "Nothing more is said",
            "The daemon says no more of this pull request. It may be older than this app.",
        ),
        Notice::Reading => ("Reading", "The forge is asked what this pull request says."),
        Notice::NotRead(WhyNotRead::NoPullRequest) => (
            "The forge does not show it",
            "It has no such pull request, or you may not read it there.",
        ),
        Notice::NotRead(WhyNotRead::NotAnswered(error)) => return not_answered(error),
    };
    (line.to_owned(), under.to_owned())
}

fn not_answered(error: &ForgeError) -> (String, String) {
    match error {
        ForgeError::NotSignedIn => (
            "Not signed in to the forge".to_owned(),
            "For GitHub, `gh auth login` does it. A refresh asks again after that.".to_owned(),
        ),
        ForgeError::ProgramMissing { program } => (
            format!("`{program}` is not there"),
            "The daemon did not find it on its `PATH`. Install it, sign in with it, and refresh."
                .to_owned(),
        ),
        ForgeError::AskedToWait { .. } => (
            "The forge asks to wait".to_owned(),
            ASKED_AFTER_THE_WAIT.to_owned(),
        ),
        ForgeError::Unreachable { reason } => {
            ("The forge cannot be reached".to_owned(), reason.clone())
        }
        ForgeError::SwitchedOff => (
            "The forge is switched off".to_owned(),
            "It is not asked until you switch it on in the menu bar.".to_owned(),
        ),
    }
}

/// How long ago `at` was, in short: `now`, `5m`, `3h`, `12d`.
pub fn age(at: Timestamp, now: Timestamp) -> String {
    match Ago::of(at, now) {
        Ago::Now => "now".to_owned(),
        Ago::Minutes(count) => format!("{count}m"),
        Ago::Hours(count) => format!("{count}h"),
        Ago::Days(count) => format!("{count}d"),
    }
}

/// When the forge said it: `read 5 minutes ago`.
pub fn read(at: Timestamp, now: Timestamp) -> String {
    format!("read {}", ago(at, now))
}

/// `5 minutes ago`.
pub(crate) fn ago(at: Timestamp, now: Timestamp) -> String {
    let (count, unit) = match Ago::of(at, now) {
        Ago::Now => return "just now".to_owned(),
        Ago::Minutes(count) => (count, "minute"),
        Ago::Hours(count) => (count, "hour"),
        Ago::Days(count) => (count, "day"),
    };
    format!("{} ago", counted(count, unit))
}

enum Ago {
    Now,
    Minutes(i64),
    Hours(i64),
    Days(i64),
}

impl Ago {
    /// A moment that is still to come, by a clock that is ahead, is now.
    fn of(at: Timestamp, now: Timestamp) -> Self {
        let passed = now - at;
        if passed < TimeDelta::minutes(1) {
            Self::Now
        } else if passed < TimeDelta::hours(1) {
            Self::Minutes(passed.num_minutes())
        } else if passed < TimeDelta::days(1) {
            Self::Hours(passed.num_hours())
        } else {
            Self::Days(passed.num_days())
        }
    }
}

/// `1 commit`, `3 commits`.
pub(crate) fn counted(count: impl Into<i64>, what: &str) -> String {
    match count.into() {
        1 => format!("1 {what}"),
        count => format!("{count} {what}s"),
    }
}

/// What stands next to when the forge said it, while it is asked again.
pub const ASKED_AGAIN: &str = "asking again";

/// What has the forge asked again.
pub const ASK_AGAIN: &str = "Ask again";

/// How a pull request stands that is not closed.
pub fn state(is_draft: bool) -> &'static str {
    match is_draft {
        true => "Draft",
        false => "Open",
    }
}

/// Who opened a pull request, when, and where it goes: `mira opened it 3 days ago, into main`. While its forge did not say
/// when, `by mira, into main`.
pub fn by_whom(line: &PullRequestLine, opened: Option<&Entry>, now: Timestamp) -> String {
    let who = match (line.is_mine, opened) {
        (true, Some(opened)) => format!("you opened it {}", ago(opened.at, now)),
        (false, Some(opened)) => format!("{} opened it {}", line.author, ago(opened.at, now)),
        (true, None) => "yours".to_owned(),
        (false, None) => format!("by {}", line.author),
    };
    match &line.base {
        Some(base) => format!("{who}, into {base}"),
        None => who,
    }
}

/// `2 of 4`.
pub fn stack(place: &StackPlace) -> String {
    format!("{} of {}", place.position, place.size)
}

/// What stands at the change of a stack that the overview is of.
/// The page has little room beside its text.
pub fn in_stack(is: InStack, layout: OverviewLayout) -> Option<&'static str> {
    match is {
        InStack::Here => Some(match layout {
            OverviewLayout::OverTheCode => "you are here",
            OverviewLayout::InPlaceOfTheCode => "here",
        }),
        InStack::Another => None,
    }
}

/// How the checks stand, the worst first, each part with the state that it is about: `2 failed`, `3 still running`, `of 13`.
pub fn checks(checks: &ChecksSaid) -> Vec<(Option<CheckState>, String)> {
    let ChecksSaid::Known {
        counts, left_out, ..
    } = checks
    else {
        return vec![(None, "the forge did not say them".to_owned())];
    };
    let Checks {
        passed,
        failed,
        running,
    } = *counts;
    let all = passed + failed + running;
    let mut says = Vec::new();
    if failed > 0 {
        says.push((Some(CheckState::Failed), format!("{failed} failed")));
    }
    if running > 0 {
        says.push((
            Some(CheckState::Running),
            format!("{running} still running"),
        ));
    }
    if says.is_empty() && all > 0 {
        says.push((Some(CheckState::Passed), format!("{passed} passed")));
    } else if all > 0 {
        says.push((None, format!("of {all}")));
    }
    if all == 0 && *left_out == 0 {
        says.push((None, "none".to_owned()));
    }
    if *left_out > 0 {
        says.push((None, format!("{left_out} more on the forge")));
    }
    says
}

/// `11 passed`.
pub fn passed(count: usize) -> String {
    format!("{count} passed")
}

pub fn check(state: CheckState) -> &'static str {
    match state {
        CheckState::Passed => "passed",
        CheckState::Failed => "failed",
        CheckState::Running => "running",
    }
}

/// That the checks are not those of the commit that the pull request is at now.
pub fn checks_are(checks: &ChecksAre) -> Option<String> {
    match checks {
        ChecksAre::OfTheHead => None,
        ChecksAre::OfAnother { commit } => Some(format!("of another commit, {commit}")),
    }
}

/// Who did it, as the forge calls them. `me` is what it calls me, while that is known.
pub fn who<'e>(entry: &'e Entry, me: Option<&str>) -> &'e str {
    match entry.by.as_deref() {
        Some(by) if me.is_some_and(|me| me.eq_ignore_ascii_case(by)) => "you",
        Some(by) => by,
        None => "Somebody",
    }
}

/// What somebody did, after who it was: `asked for changes, with 3 comments on lines`.
pub fn did(what: &Did) -> String {
    match what {
        Did::Opened => "opened it".to_owned(),
        Did::Commits { count, last } => {
            let count = i64::try_from(*count).unwrap_or(i64::MAX);
            format!("added {} {last}", counted(count, "commit"))
        }
        Did::Pushed { head, how } => {
            let how = match how {
                Pushed::Added => "pushed",
                Pushed::Replaced => "force-pushed",
            };
            with(how, head.as_deref())
        }
        Did::Commented => "commented".to_owned(),
        Did::Reviewed { verdict, comments } => {
            let verdict = match verdict {
                ForgeVerdict::Commented => "reviewed",
                ForgeVerdict::Approved => "approved",
                ForgeVerdict::RequestedChanges => "asked for changes",
                ForgeVerdict::Dismissed => "wrote a review that no longer counts",
            };
            match comments {
                0 => verdict.to_owned(),
                1 => format!("{verdict}, with 1 comment on a line"),
                comments => format!("{verdict}, with {comments} comments on lines"),
            }
        }
        Did::Merged { commit } => with("merged it", commit.as_deref()),
    }
}

fn with(what: &str, commit: Option<&str>) -> String {
    match commit {
        Some(commit) => format!("{what} {commit}"),
        None => what.to_owned(),
    }
}

/// What stands under a text that is only its beginning.
pub fn cut(shown: Shown) -> Option<&'static str> {
    match shown {
        Shown::Whole => None,
        Shown::Cut => Some("This is only its beginning. All of it is on the forge."),
    }
}

/// That there is more than the entries that are listed.
pub fn left_out(entries: u32) -> Option<String> {
    match entries {
        0 => None,
        1 => Some("1 more on the forge".to_owned()),
        entries => Some(format!("{entries} more on the forge")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(moment: &str) -> Timestamp {
        moment.parse().expect("a moment")
    }

    #[test]
    fn that_no_pull_request_is_known_does_not_say_that_a_forge_was_asked() {
        let (line, under) = notice(&Notice::NoPullRequest, Connection::Live);
        assert_eq!(line, "No pull request is known");
        assert!(!under.contains("No forge knows"), "{under}");
    }

    #[test]
    fn a_program_that_is_missing_is_named_and_the_forge_is_not_said_to_be_out_of_reach() {
        let (line, under) = not_answered(&ForgeError::ProgramMissing {
            program: "gh".to_owned(),
        });
        assert_eq!(line, "`gh` is not there");
        assert!(under.contains("Install it, sign in"), "{under}");
    }

    #[test]
    fn a_forge_that_asks_to_wait_is_asked_again_by_a_refresh_and_not_by_itself() {
        let waits = ForgeError::AskedToWait {
            until: at("2026-12-30T12:00:00Z"),
        };
        let (line, under) = not_answered(&waits);
        assert_eq!(line, "The forge asks to wait");
        assert_eq!(under, "A refresh after that asks it again.");
    }

    #[test]
    fn an_age_is_in_its_largest_unit_and_what_is_still_to_come_is_now() {
        let now = at("2026-12-30T12:00:00Z");
        let ages = [
            ("2026-12-30T12:05:00Z", "now", "read just now"),
            ("2026-12-30T11:59:01Z", "now", "read just now"),
            ("2026-12-30T11:59:00Z", "1m", "read 1 minute ago"),
            ("2026-12-30T11:55:00Z", "5m", "read 5 minutes ago"),
            ("2026-12-30T10:00:00Z", "2h", "read 2 hours ago"),
            ("2026-12-18T10:00:00Z", "12d", "read 12 days ago"),
        ];
        for (moment, short, long) in ages {
            assert_eq!(age(at(moment), now), short);
            assert_eq!(read(at(moment), now), long);
        }
    }

    #[test]
    fn the_checks_say_what_failed_first_and_never_that_there_are_none_when_that_is_not_known() {
        let says = |failed, running, passed, left_out| {
            let known = ChecksSaid::Known {
                counts: Checks {
                    passed,
                    failed,
                    running,
                },
                open: Vec::new(),
                passed: Vec::new(),
                left_out,
            };
            let says = checks(&known).into_iter().map(|(_, says)| says);
            says.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(says(2, 0, 11, 0), "2 failed of 13");
        assert_eq!(says(1, 3, 9, 0), "1 failed 3 still running of 13");
        assert_eq!(says(0, 0, 13, 0), "13 passed");
        assert_eq!(says(0, 0, 100, 60), "100 passed 60 more on the forge");
        assert_eq!(says(0, 0, 0, 0), "none");
        assert_eq!(says(0, 0, 0, 4), "4 more on the forge");
        assert_eq!(
            checks(&ChecksSaid::NotSaid)[0].1,
            "the forge did not say them"
        );
    }

    #[test]
    fn what_somebody_did_is_said_after_who_it_was() {
        let commits = |count| {
            did(&Did::Commits {
                count,
                last: "a41f9c2".into(),
            })
        };
        assert_eq!(commits(1), "added 1 commit a41f9c2");
        assert_eq!(commits(2), "added 2 commits a41f9c2");
        let review = |verdict, comments| did(&Did::Reviewed { verdict, comments });
        assert_eq!(review(ForgeVerdict::Approved, 0), "approved");
        assert_eq!(
            review(ForgeVerdict::RequestedChanges, 3),
            "asked for changes, with 3 comments on lines"
        );
        assert_eq!(did(&Did::Merged { commit: None }), "merged it");
    }
}
