//! Review's types as the wire's: what `komrade_review_api` carries of each.

use komrade_review::{
    Checkout, Concern, Entry, FeedError, Group, Inbox, PullRequestSummary, RefreshError, Source,
    SourceKind, SourceStatus,
};
use komrade_review_api as api;

pub(crate) fn inbox(inbox: &Inbox) -> api::Inbox {
    api::Inbox {
        sources: inbox.sources.iter().map(source).collect(),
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

fn source(source: &Source) -> api::Source {
    api::Source {
        source: match &source.kind {
            SourceKind::Sessions => api::SourceKind::Sessions,
            SourceKind::Forge(host) => api::SourceKind::Forge {
                host: host.to_string(),
            },
        },
        status: status(&source.status),
    }
}

fn status(status: &SourceStatus) -> api::SourceStatus {
    match status {
        SourceStatus::Waiting => api::SourceStatus::Waiting,
        SourceStatus::Current { at } => api::SourceStatus::Current { at: *at },
        SourceStatus::Old { since, error } => api::SourceStatus::Old {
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

fn group(group: &Group) -> api::RepositoryInbox {
    api::RepositoryInbox {
        repository: group.repository.clone(),
        stacks: group.stacks.iter().map(entry).collect(),
    }
}

fn entry(entry: &Entry) -> api::Entry {
    let change = &entry.change;
    api::Entry {
        branch: change.id().branch.to_string(),
        base: change.base().map(ToString::to_string),
        pull_request: change.pull_request().map(pull_request),
        checkouts: change.checkouts().iter().map(checkout).collect(),
        children: entry.children.iter().map(self::entry).collect(),
    }
}

fn checkout(checkout: &Checkout) -> api::Checkout {
    api::Checkout {
        worktree: checkout.worktree.to_string_lossy().into_owned(),
        project: checkout.project.as_ref().map(ToString::to_string),
        sessions: checkout.sessions.clone(),
        started_from: checkout.started_from.as_ref().map(ToString::to_string),
    }
}

fn pull_request(pull_request: &PullRequestSummary) -> api::PullRequest {
    api::PullRequest {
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
        concern: pull_request.concern.map(|concern| match concern {
            Concern::OpenedByMe => api::Concern::OpenedByMe,
            Concern::AsksMyReview => api::Concern::AsksMyReview,
        }),
    }
}
