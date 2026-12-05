//! Review's types as the wire's: what `komrade_review_api` carries of each.

use komrade_review::{
    Attachment, BranchName, ChangeContent, ChangeId, ChangeSummary, ChangeUpdate, Concern,
    FeedError, Group, Inbox, PullRequestSummary, RefreshError, Row, Source, SourceStatus,
    StackPlace,
};
use komrade_review_api as api;

pub(crate) fn inbox(inbox: &Inbox) -> api::Inbox {
    api::Inbox {
        sources: inbox.sources.iter().map(source).collect(),
        groups: inbox.groups.iter().map(group).collect(),
    }
}

pub(crate) fn refresh_error(error: RefreshError) -> api::RefreshError {
    match error {
        RefreshError::UnknownRepository { repository } => {
            api::RefreshError::UnknownRepository { repository }
        }
    }
}

/// The change that `name` names. `None` for a name whose branch is none that git has, which names no change.
pub(crate) fn change_id(name: &api::ChangeName) -> Option<ChangeId> {
    Some(ChangeId {
        repository: name.repository.clone(),
        branch: BranchName::new(&name.branch).ok()?,
    })
}

pub(crate) fn change_name(change: &ChangeId) -> api::ChangeName {
    api::ChangeName {
        repository: change.repository.clone(),
        branch: change.branch.to_string(),
    }
}

pub(crate) fn content(content: &ChangeContent) -> api::ChangeContent {
    api::ChangeContent {
        summary: summary(&content.summary),
    }
}

pub(crate) fn content_change(update: &ChangeUpdate) -> api::ContentChange {
    match update {
        ChangeUpdate::Summary(now) => {
            api::ContentChange::PullRequestChanged(Box::new(summary(now)))
        }
        ChangeUpdate::Left => api::ContentChange::Left,
    }
}

fn summary(summary: &ChangeSummary) -> api::ChangeSummary {
    api::ChangeSummary {
        base: summary.base.as_ref().map(ToString::to_string),
        pull_request: summary.pull_request.as_ref().map(pull_request),
        stack: summary.stack.as_ref().map(stack_place),
        forge: summary.forge.as_ref().map(source),
    }
}

fn stack_place(place: &StackPlace) -> api::StackPlace {
    api::StackPlace {
        position: place.position,
        size: place.size,
        id: place.id.clone(),
    }
}

fn source(source: &Source) -> api::Source {
    api::Source {
        id: source.id.to_string(),
        title: source.title.clone(),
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

fn group(group: &Group) -> api::Group {
    api::Group {
        id: group.id.to_string(),
        title: group.title.clone(),
        rows: group.rows.iter().map(row).collect(),
    }
}

fn row(row: &Row) -> api::Row {
    api::Row {
        id: row.id.to_string(),
        title: row.title.clone(),
        badges: row.badges.clone(),
        attachments: row.attachments.iter().map(attachment).collect(),
        children: row.children.iter().map(self::row).collect(),
    }
}

fn attachment(attachment: &Attachment) -> api::Attachment {
    match attachment {
        Attachment::Session { id } => api::Attachment::Session { id: id.clone() },
        Attachment::Worktree { path } => api::Attachment::Worktree {
            path: path.to_string_lossy().into_owned(),
        },
        Attachment::Branch { change, base } => api::Attachment::Branch {
            repository: change.repository.clone(),
            branch: change.branch.to_string(),
            base: base.as_ref().map(ToString::to_string),
        },
        Attachment::PullRequest(summary) => api::Attachment::PullRequest(pull_request(summary)),
        Attachment::Stack(place) => api::Attachment::Stack {
            position: place.position,
            size: place.size,
            id: place.id.clone(),
        },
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
