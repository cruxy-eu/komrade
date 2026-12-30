//! What a forge says of a pull request in full, as the wire's.

use komrade_review::{
    CheckState, ContentError, ContentNow, ForgeChecks, ForgeVerdict, Happened, ItemText,
    KnownContent, Pushed, TimelineEntry,
};
use komrade_review_api as api;

pub(super) fn content(now: &ContentNow) -> api::PullRequestContent {
    let last = |known: &Option<_>| known.as_deref().map(read);
    match now {
        ContentNow::Reading { known } => api::PullRequestContent::Reading { last: last(known) },
        ContentNow::Read(known) => api::PullRequestContent::Read { last: read(known) },
        ContentNow::NotRead { error, known } => api::PullRequestContent::NotRead {
            why: match error {
                ContentError::NoPullRequest => api::WhyNotRead::NoPullRequest,
                ContentError::NotAnswered { error } => {
                    api::WhyNotRead::NotAnswered(super::forge_error(error))
                }
            },
            last: last(known),
        },
    }
}

fn read(known: &KnownContent) -> api::ReadContent {
    let content = &known.content;
    api::ReadContent {
        at: known.at,
        head_commit: content.head_commit.to_string(),
        description: text(&content.description),
        checks: match &content.checks {
            ForgeChecks::NotSaid => api::HeadChecks::NotSaid,
            ForgeChecks::Known { checks, left_out } => api::HeadChecks::Known {
                checks: checks
                    .iter()
                    .map(|check| api::Check {
                        name: check.name.clone(),
                        state: match check.state {
                            CheckState::Passed => api::CheckState::Passed,
                            CheckState::Failed => api::CheckState::Failed,
                            CheckState::Running => api::CheckState::Running,
                        },
                        url: check.url.clone(),
                    })
                    .collect(),
                left_out: *left_out,
            },
        },
        timeline: api::Timeline {
            entries: content.timeline.entries.iter().map(entry).collect(),
            left_out: content.timeline.left_out,
        },
    }
}

fn entry(entry: &TimelineEntry) -> api::TimelineEntry {
    api::TimelineEntry {
        by: entry.by.clone(),
        at: entry.at,
        what: match &entry.what {
            Happened::Push { head, how } => api::Happened::Push {
                head: head.as_ref().map(ToString::to_string),
                how: match how {
                    Pushed::Added => api::Pushed::Added,
                    Pushed::Replaced => api::Pushed::Replaced,
                },
            },
            Happened::Commit { commit, title } => api::Happened::Commit {
                commit: commit.to_string(),
                title: text(title),
            },
            Happened::Comment { text: said, url } => api::Happened::Comment {
                text: text(said),
                url: url.clone(),
            },
            Happened::Review {
                verdict,
                text: said,
                comments,
                url,
            } => api::Happened::Review {
                verdict: match verdict {
                    ForgeVerdict::Commented => api::ForgeVerdict::Commented,
                    ForgeVerdict::Approved => api::ForgeVerdict::Approved,
                    ForgeVerdict::RequestedChanges => api::ForgeVerdict::RequestedChanges,
                    ForgeVerdict::Dismissed => api::ForgeVerdict::Dismissed,
                },
                text: text(said),
                comments: *comments,
                url: url.clone(),
            },
            Happened::Merge { commit } => api::Happened::Merge {
                commit: commit.as_ref().map(ToString::to_string),
            },
        },
    }
}

fn text(text: &ItemText) -> api::ItemText {
    api::ItemText::new(text.clone().into_string())
}
