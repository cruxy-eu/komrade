//! Review's types as the wire's: what `komrade_review_api` carries of each.

use komrade_review::{Entry, FeedError, ForgeStatus, Group, Inbox, Reason, RefreshError};
use komrade_review_api as api;

pub(crate) fn inbox(inbox: &Inbox) -> api::Inbox {
    api::Inbox {
        repositories: inbox.groups.iter().map(group).collect(),
    }
}

pub(crate) fn refresh_error(error: RefreshError) -> api::RefreshError {
    match error {
        RefreshError::UnknownRepository { repository } => {
            api::RefreshError::UnknownRepository { repository }
        }
    }
}

fn group(group: &Group) -> api::RepositoryInbox {
    api::RepositoryInbox {
        repository: group.repository.clone(),
        status: status(&group.status),
        stacks: group.stacks.iter().map(entry).collect(),
    }
}

fn status(status: &ForgeStatus) -> api::ForgeStatus {
    match status {
        ForgeStatus::Asking => api::ForgeStatus::Asking,
        ForgeStatus::Current { at } => api::ForgeStatus::Current { at: *at },
        ForgeStatus::Old { since, error } => api::ForgeStatus::Old {
            since: *since,
            error: forge_error(error),
        },
    }
}

fn forge_error(error: &FeedError) -> api::ForgeError {
    match error {
        FeedError::NotSignedIn => api::ForgeError::NotSignedIn,
        FeedError::AskedToWait { until } => api::ForgeError::AskedToWait { until: *until },
        FeedError::Unreachable { reason } => api::ForgeError::Unreachable {
            reason: reason.clone(),
        },
    }
}

fn entry(entry: &Entry) -> api::Entry {
    let change = &entry.change;
    let pull_request = change.pull_request();
    api::Entry {
        branch: change.id().branch.to_string(),
        reason: match entry.reason {
            Reason::Mine => api::Reason::Mine,
            Reason::Asked => api::Reason::Asked,
            Reason::Stacked => api::Reason::Stacked,
            Reason::Below => api::Reason::Below,
        },
        base: change.base().to_string(),
        pull_request: api::PullRequest {
            number: pull_request.number.get(),
            title: pull_request.title.clone(),
            author: pull_request.author.clone(),
            draft: pull_request.draft,
            head_commit: pull_request.head_commit.to_string(),
            checks: api::Checks {
                passed: pull_request.checks.passed,
                failed: pull_request.checks.failed,
                running: pull_request.checks.running,
            },
            updated_at: pull_request.updated_at,
            url: pull_request.url.clone(),
        },
        children: entry.children.iter().map(self::entry).collect(),
    }
}
