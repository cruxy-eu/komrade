//! What GitHub says of a pull request in full, in the words of review.

use komrade_github::{Check, HeadChecks, Verdict, WholePullRequest};
use komrade_review::{
    CheckState, CommitId, ContentError, FeedError, ForgeCheck, ForgeChecks, ForgeContent,
    ForgeVerdict, Happened, LongText, Opened, Pushed, Timeline, TimelineEntry,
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
        opened: Opened {
            by: whole.opened_by,
            at: whole.opened_at,
        },
        description: LongText::whole(whole.description.0),
        checks: match whole.checks {
            HeadChecks::NotSaid => ForgeChecks::NotSaid,
            HeadChecks::Known { checks, left_out } => ForgeChecks::Known {
                checks: checks_of(checks),
                left_out,
            },
        },
        timeline: Timeline {
            entries: entries.collect(),
            left_out: whole.timeline.left_out,
        },
    })
}

/// The checks, each under its workflow as GitHub shows it: `CI / test`.
/// Where that would be one name for two of them, it says what tells them apart: `CI / test (push)`.
fn checks_of(checks: Vec<Check>) -> Vec<ForgeCheck> {
    let names: Vec<String> = checks
        .iter()
        .map(|check| {
            let of_its_name = |other: &&Check| name_of(other) == name_of(check);
            let same: Vec<&Check> = checks.iter().filter(of_its_name).collect();
            let apart: Vec<&str> = [event_of, file_of, app_of]
                .into_iter()
                .filter(|part| same.iter().any(|other| part(other) != part(check)))
                .filter_map(|part| part(check))
                .collect();
            match apart.as_slice() {
                [] => name_of(check),
                apart => format!("{} ({})", name_of(check), apart.join(", ")),
            }
        })
        .collect();
    let named = names.into_iter().zip(checks);
    named
        .map(|(name, check)| ForgeCheck {
            name,
            state: match check.state {
                komrade_github::CheckState::Passed => CheckState::Passed,
                komrade_github::CheckState::Failed => CheckState::Failed,
                komrade_github::CheckState::Running => CheckState::Running,
            },
            url: check.url,
        })
        .collect()
}

fn name_of(check: &Check) -> String {
    match &check.workflow {
        Some(workflow) => format!("{} / {}", workflow.name, check.name),
        None => check.name.clone(),
    }
}

fn event_of(check: &Check) -> Option<&str> {
    check.workflow.as_ref().map(|it| it.event.as_str())
}

/// The name of the file of its workflow, which is the end of its path.
fn file_of(check: &Check) -> Option<&str> {
    let path = &check.workflow.as_ref()?.path;
    path.rsplit('/').next()
}

fn app_of(check: &Check) -> Option<&str> {
    check.app.as_deref()
}

/// `None` for a commit whose name is none.
fn entry(entry: komrade_github::TimelineEntry) -> Option<TimelineEntry> {
    let named = |commit: Option<String>| commit.and_then(|it| CommitId::new(&it).ok());
    let text = |text: komrade_github::ItemText| LongText::whole(text.0);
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
            opened_by: Some("tom".into()),
            opened_at: at(5),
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
                    title: LongText::whole("Stop it"),
                },
                Happened::Merge { commit: None },
            ]
        );
        assert_eq!(timeline.left_out, 7);
    }

    /// The check `test` of the workflow `CI` in `file`, which `event` started.
    fn check(file: &str, event: &str) -> Check {
        Check {
            name: "test".into(),
            app: Some("github-actions".into()),
            workflow: Some(komrade_github::WorkflowOf {
                name: "CI".into(),
                path: format!("/acme/widgets/actions/workflows/{file}"),
                event: event.into(),
            }),
            state: komrade_github::CheckState::Failed,
            url: None,
        }
    }

    fn names(checks: Vec<Check>) -> Vec<String> {
        checks_of(checks).into_iter().map(|it| it.name).collect()
    }

    #[test]
    fn a_check_has_its_workflow_before_its_name_and_says_more_only_where_two_would_read_the_same() {
        let push = check("ci.yml", "push");
        let of_an_app = |app: &str| Check {
            app: Some(app.into()),
            workflow: None,
            ..push.clone()
        };

        assert_eq!(
            names(vec![push.clone(), of_an_app("cla")]),
            ["CI / test", "test"]
        );
        assert_eq!(
            names(vec![push.clone(), check("ci.yml", "pull_request")]),
            ["CI / test (push)", "CI / test (pull_request)"]
        );
        assert_eq!(
            names(vec![push.clone(), check("nightly.yml", "push")]),
            ["CI / test (ci.yml)", "CI / test (nightly.yml)"]
        );
        assert_eq!(
            names(vec![of_an_app("one"), of_an_app("two")]),
            ["test (one)", "test (two)"]
        );
        // Nothing that GitHub says tells them apart, but their pages.
        assert_eq!(names(vec![push.clone(), push]), ["CI / test", "CI / test"]);
    }

    #[test]
    fn checks_that_are_not_said_stay_so_and_a_pull_request_that_is_not_there_is_none() {
        let read = content(Some(said(vec![]))).expect("it is there");
        assert_eq!(read.checks, ForgeChecks::NotSaid);
        assert_eq!(read.opened.by.as_deref(), Some("tom"));
        assert_eq!(content(None), Err(ContentError::NoPullRequest));
    }
}
