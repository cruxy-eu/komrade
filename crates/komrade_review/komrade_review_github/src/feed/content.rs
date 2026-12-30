//! What GitHub says of a pull request in full, in the words of review.

use komrade_github::{HeadChecks, Verdict, WholePullRequest};
use komrade_review::{
    CheckState, CommitId, ContentError, FeedError, ForgeCheck, ForgeChecks, ForgeContent,
    ForgeVerdict, Happened, ItemText, Pushed, Timeline, TimelineEntry,
};

/// `whole` in the words of review, or that GitHub has no such pull request.
pub(crate) fn content(whole: Option<WholePullRequest>) -> Result<ForgeContent, ContentError> {
    let whole = whole.ok_or(ContentError::NoPullRequest)?;
    let head_commit = CommitId::new(&whole.head_commit).map_err(|_| ContentError::NotAnswered {
        error: FeedError::Unreachable {
            reason: "GitHub names a head that is no commit".into(),
        },
    })?;
    let entries = whole.timeline.entries.into_iter().filter_map(entry);
    Ok(ForgeContent {
        head_commit,
        description: ItemText::new(whole.description.0),
        checks: match whole.checks {
            HeadChecks::NotSaid => ForgeChecks::NotSaid,
            HeadChecks::Known { checks, left_out } => ForgeChecks::Known {
                checks: checks.into_iter().map(check).collect(),
                left_out,
            },
        },
        timeline: Timeline {
            entries: entries.collect(),
            left_out: whole.timeline.left_out,
        },
    })
}

/// Its name has its workflow before it, as GitHub shows it: `CI / test`.
fn check(check: komrade_github::Check) -> ForgeCheck {
    ForgeCheck {
        name: match check.workflow {
            Some(workflow) => format!("{workflow} / {}", check.name),
            None => check.name,
        },
        state: match check.state {
            komrade_github::CheckState::Passed => CheckState::Passed,
            komrade_github::CheckState::Failed => CheckState::Failed,
            komrade_github::CheckState::Running => CheckState::Running,
        },
        url: check.url,
    }
}

/// `None` for a commit whose name is none.
fn entry(entry: komrade_github::TimelineEntry) -> Option<TimelineEntry> {
    let named = |commit: Option<String>| commit.and_then(|it| CommitId::new(&it).ok());
    let text = |text: komrade_github::ItemText| ItemText::new(text.0);
    Some(TimelineEntry {
        by: entry.by,
        at: entry.at,
        what: match entry.what {
            komrade_github::Happened::Commit { commit, title } => Happened::Commit {
                commit: CommitId::new(&commit).ok()?,
                title: text(title),
            },
            komrade_github::Happened::ForcePush { commit } => Happened::Push {
                head: named(commit),
                how: Pushed::Replaced,
            },
            komrade_github::Happened::Comment { text: said, url } => Happened::Comment {
                text: text(said),
                url,
            },
            komrade_github::Happened::Review {
                verdict,
                text: said,
                comments,
                url,
            } => Happened::Review {
                verdict: match verdict {
                    Verdict::Commented => ForgeVerdict::Commented,
                    Verdict::Approved => ForgeVerdict::Approved,
                    Verdict::RequestedChanges => ForgeVerdict::RequestedChanges,
                    Verdict::Dismissed => ForgeVerdict::Dismissed,
                },
                text: text(said),
                comments,
                url,
            },
            komrade_github::Happened::Merge { commit } => Happened::Merge {
                commit: named(commit),
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::*;

    const HEAD: &str = "1111111111111111111111111111111111111111";

    fn said(what: Vec<komrade_github::Happened>) -> WholePullRequest {
        let at = |minute| Utc.with_ymd_and_hms(2026, 12, 29, 9, minute, 0).unwrap();
        // The second one was made before the first: a commit that was pushed late.
        let entries = what.into_iter().zip([30, 10, 40]);
        WholePullRequest {
            head_commit: HEAD.into(),
            description: komrade_github::ItemText("It stops.".into()),
            checks: HeadChecks::NotSaid,
            timeline: komrade_github::Timeline {
                entries: entries
                    .map(|(what, minute)| komrade_github::TimelineEntry {
                        by: Some("tom".into()),
                        at: at(minute),
                        what,
                    })
                    .collect(),
                left_out: 7,
            },
        }
    }

    #[test]
    fn the_timeline_stays_in_the_order_of_github_and_a_force_push_takes_the_place_of_what_was_there()
     {
        let head = CommitId::new(HEAD).unwrap();
        let whole = said(vec![
            komrade_github::Happened::ForcePush {
                commit: Some(HEAD.into()),
            },
            komrade_github::Happened::Commit {
                commit: HEAD.into(),
                title: komrade_github::ItemText("Stop it".into()),
            },
            komrade_github::Happened::Merge { commit: None },
        ]);

        let timeline = content(Some(whole)).expect("it is there").timeline;

        let what: Vec<Happened> = timeline.entries.into_iter().map(|it| it.what).collect();
        assert_eq!(
            what,
            [
                Happened::Push {
                    head: Some(head.clone()),
                    how: Pushed::Replaced,
                },
                Happened::Commit {
                    commit: head,
                    title: ItemText::new("Stop it"),
                },
                Happened::Merge { commit: None },
            ]
        );
        assert_eq!(timeline.left_out, 7);
    }

    #[test]
    fn a_check_has_its_workflow_before_its_name_and_checks_that_are_not_said_stay_so() {
        let named = |workflow: Option<&str>| {
            check(komrade_github::Check {
                name: "test".into(),
                workflow: workflow.map(str::to_owned),
                state: komrade_github::CheckState::Failed,
                url: None,
            })
        };
        assert_eq!(named(Some("CI")).name, "CI / test");
        assert_eq!(named(None).name, "test");
        assert_eq!(named(None).state, CheckState::Failed);

        let read = content(Some(said(vec![]))).expect("it is there");
        assert_eq!(read.checks, ForgeChecks::NotSaid);
        assert_eq!(content(None), Err(ContentError::NoPullRequest));
    }
}
