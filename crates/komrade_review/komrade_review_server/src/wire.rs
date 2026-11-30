//! Review's types as the wire's: what `komrade_review_api` carries of each.

use komrade_review::{
    Change, Checkout, Entry, FeedError, ForgeStatus, Group, Inbox, Reason, RefreshError,
};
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
        ForgeStatus::NoForge => api::ForgeStatus::NoForge,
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
        FeedError::NotSignedIn { .. } => api::ForgeError::NotSignedIn,
        FeedError::NotFound { .. } => api::ForgeError::NotFound,
        FeedError::AskedToWait { until, .. } => api::ForgeError::AskedToWait { until: *until },
        FeedError::Unreachable { reason, .. } => api::ForgeError::Unreachable {
            reason: reason.clone(),
        },
    }
}

fn entry(entry: &Entry) -> api::Entry {
    let change: &Change = &entry.change;
    api::Entry {
        branch: change.id().branch.to_string(),
        reason: match entry.reason {
            Reason::Mine => api::Reason::Mine,
            Reason::Stacked => api::Reason::Stacked,
            Reason::Below => api::Reason::Below,
        },
        base: change.base().to_string(),
        local: change.local().map(|state| api::LocalState {
            head_commit: state.head_commit.to_string(),
            ahead: state.ahead,
            unpushed: state.unpushed,
            uncommitted: state.uncommitted,
            diff: state.diff.to_string(),
        }),
        pull_request: change.pull_request().map(|pr| api::PullRequest {
            number: pr.number.get(),
            title: pr.title.clone(),
            author: pr.author.clone(),
            draft: pr.draft,
            head_commit: pr.head_commit.to_string(),
            checks: api::Checks {
                passed: pr.checks.passed,
                failed: pr.checks.failed,
                running: pr.checks.running,
            },
            updated_at: pr.updated_at,
            url: pr.url.clone(),
        }),
        checkouts: change.checkouts().iter().map(checkout).collect(),
        children: entry.children.iter().map(self::entry).collect(),
    }
}

fn checkout(checkout: &Checkout) -> api::Checkout {
    api::Checkout {
        machine: checkout.machine.clone(),
        worktree: checkout.worktree.display().to_string(),
        project: checkout.project.as_ref().map(ToString::to_string),
        session: checkout.session.clone(),
        started_from: checkout.started_from.as_ref().map(ToString::to_string),
    }
}
