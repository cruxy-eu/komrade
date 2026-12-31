//! The types of review and of the inbox as the wire's: what `komrade_review_api` carries of each.

mod content;
mod merging;

use komrade_kernel::Repository;
use komrade_review::{
    BranchName, ChangeContent, ChangeFiles, ChangeHead, ChangeHeads, ChangeId, ChangeSummary,
    ChangeUpdate, ChangedFile, CheckedBranch, CheckedPullRequest, Checks, Commit, CommitId,
    CommitRange, Concern, FeedError, FetchError, FileAtHead, FileMarks, FileSince, FileStatus,
    FilesAtHead, HeadAt, ItemText, ItemTextError, LineRange, Looked, MarkError, MarkMoves,
    MarkSeenError, MarkViewedError, PullRequestSummary, ReadError, ReadState, RefreshError,
    Request, SinceSeen, SinceVerdict, Source, SourceKind, SourceStatus, StackPlace, StackedChange,
    Timestamp, UnmergedState, Verdict, VerdictNow, ViewState,
};
use komrade_review_api as api;
use komrade_review_inbox::{Adoption, Attachment, CheckoutAt, Group, Inbox, Row};

pub(crate) use merging::{can_merge, can_merge_error, merge, merge_error, mergeable};

pub(crate) fn inbox(inbox: &Inbox) -> api::Inbox {
    api::Inbox {
        sources: inbox.sources.iter().map(source).collect(),
        groups: inbox.groups.iter().map(group).collect(),
    }
}

pub(crate) fn file_at_head(
    read: Result<Option<FileAtHead>, ReadError>,
    head: &CommitId,
    path: String,
) -> Result<api::FileAtHead, api::ReadFileError> {
    match read {
        Ok(Some(FileAtHead::Text(text))) => Ok(api::FileAtHead::Text {
            text: api::FileText::new(text),
        }),
        Ok(Some(FileAtHead::Binary { bytes })) => Ok(api::FileAtHead::Binary { bytes }),
        Ok(Some(FileAtHead::TooLarge { bytes })) => Ok(api::FileAtHead::TooLarge {
            bytes,
            most: FileAtHead::MOST_BYTES,
        }),
        Ok(Some(FileAtHead::SymbolicLink { target })) => {
            Ok(api::FileAtHead::SymbolicLink { target })
        }
        Ok(Some(FileAtHead::Submodule { commit })) => Ok(api::FileAtHead::Submodule { commit }),
        Ok(None) => Err(api::ReadFileError::NoSuchFile { path }),
        Err(ReadError::NotFetched) => Err(api::ReadFileError::NotHeld {
            head: head.to_string(),
        }),
        Err(error @ ReadError::Failed) => Err(api::ReadFileError::NotRead {
            reason: error.to_string(),
        }),
    }
}

pub(crate) fn item_text(
    read: Result<ItemText, ItemTextError>,
) -> Result<api::ItemText, api::ReadItemTextError> {
    read.map(|text| api::ItemText::new(text.into_string()))
        .map_err(|error| match error {
            ItemTextError::NoForge { repository } => api::ReadItemTextError::NoForge { repository },
            ItemTextError::NoItem { repository, number } => {
                api::ReadItemTextError::NoItem { repository, number }
            }
            ItemTextError::NotAnswered {
                error: FeedError::SwitchedOff,
            } => api::ReadItemTextError::SwitchedOff,
            ItemTextError::NotAnswered { error } => api::ReadItemTextError::NotAnswered {
                reason: error.to_string(),
            },
        })
}

pub(crate) fn refresh_error(error: RefreshError) -> api::RefreshError {
    match error {
        RefreshError::UnknownRepository { repository } => {
            api::RefreshError::UnknownRepository { repository }
        }
    }
}

pub(crate) fn mark_error(error: MarkError) -> api::MarkError {
    match error {
        MarkError::UnknownChange { change } => api::MarkError::UnknownChange {
            repository: change.repository,
            branch: change.branch.to_string(),
        },
    }
}

pub(crate) fn mark_seen_error(error: MarkSeenError) -> api::MarkSeenError {
    match error {
        MarkSeenError::UnknownChange { change } => api::MarkSeenError::UnknownChange {
            repository: change.repository,
            branch: change.branch.to_string(),
        },
        MarkSeenError::NotRead { head, error } => match error {
            ReadError::NotFetched => api::MarkSeenError::NotHeld {
                head: head.to_string(),
            },
            ReadError::Failed => api::MarkSeenError::NotRead {
                reason: error.to_string(),
            },
        },
    }
}

pub(crate) fn mark_viewed_error(error: MarkViewedError) -> api::MarkViewedError {
    match error {
        MarkViewedError::UnknownChange { change } => api::MarkViewedError::UnknownChange {
            repository: change.repository,
            branch: change.branch.to_string(),
        },
        MarkViewedError::NoFiles { .. } => api::MarkViewedError::NoFiles,
        MarkViewedError::AnotherHead { head, now } => api::MarkViewedError::AnotherHead {
            head: head.to_string(),
            now: now.to_string(),
        },
        MarkViewedError::AnotherBase { base, now } => api::MarkViewedError::AnotherBase {
            base: base.to_string(),
            now: now.to_string(),
        },
        MarkViewedError::NoSuchFile { path } => api::MarkViewedError::NoSuchFile { path },
    }
}

pub(crate) fn seen_mark(seen: CommitRange) -> api::SeenMark {
    api::SeenMark {
        head: seen.head.to_string(),
        base: seen.base.to_string(),
    }
}

pub(crate) fn view_state(state: ViewState) -> api::ViewState {
    match state {
        ViewState::Viewed => api::ViewState::Viewed,
        ViewState::NotViewed => api::ViewState::NotViewed,
    }
}

/// The change that `name` names, and the head that counts for its follower.
/// `None` for a name whose branch is none that git has, which names no change.
pub(crate) fn change_id(name: &api::ChangeName) -> Option<(ChangeId, ChangeHead)> {
    let change = ChangeId {
        repository: name.repository.clone(),
        branch: BranchName::new(&name.branch).ok()?,
    };
    Some((change, head(name.unread)))
}

/// What `mark-read` asks for. `None` when what names the change or the head is no branch or no commit.
pub(crate) fn marked_read(mark: &api::MarkRead) -> Option<Request> {
    let change = ChangeId {
        repository: mark.repository.clone(),
        branch: BranchName::new(&mark.branch).ok()?,
    };
    Some(Request::MarkRead {
        change,
        head: CommitId::new(&mark.head).ok()?,
        moves: match &mark.moves {
            api::MarkMoves::Forward => MarkMoves::Forward,
            api::MarkMoves::From(from) => MarkMoves::From(CommitId::new(from).ok()?),
        },
    })
}

/// What `mark-unread` asks for. `None` when what names the change or the commit is no branch or no commit.
pub(crate) fn marked_unread(mark: &api::MarkUnread) -> Option<Request> {
    let from = mark.from.as_deref().map(CommitId::new).transpose();
    Some(Request::MarkUnread {
        change: ChangeId {
            repository: mark.repository.clone(),
            branch: BranchName::new(&mark.branch).ok()?,
        },
        from: from.ok()?,
    })
}

/// The change that `mark-seen` names, and the state of it that I have seen.
pub(crate) fn marked_seen(
    mark: api::MarkSeen,
) -> Result<(ChangeId, CommitRange), api::MarkSeenError> {
    match named(&mark.repository, &mark.branch).zip(range(&mark.head, &mark.base)) {
        Some(asked) => Ok(asked),
        None => Err(api::MarkSeenError::UnknownChange {
            repository: mark.repository,
            branch: mark.branch,
        }),
    }
}

/// The change that `unmark-seen` names.
pub(crate) fn unmarked_seen(mark: api::UnmarkSeen) -> Result<ChangeId, api::MarkError> {
    named(&mark.repository, &mark.branch).ok_or(api::MarkError::UnknownChange {
        repository: mark.repository,
        branch: mark.branch,
    })
}

/// What `mark-viewed` asks of review.
pub(crate) fn marked_viewed(mark: api::MarkViewed) -> Result<Request, api::MarkViewedError> {
    let at = range(&mark.head, &mark.base);
    match named(&mark.repository, &mark.branch).zip(at) {
        Some((change, at)) => Ok(Request::MarkViewed {
            change,
            at,
            path: mark.path,
        }),
        None => Err(api::MarkViewedError::UnknownChange {
            repository: mark.repository,
            branch: mark.branch,
        }),
    }
}

/// What `unmark-viewed` asks of review.
pub(crate) fn unmarked_viewed(mark: api::UnmarkViewed) -> Result<Request, api::MarkViewedError> {
    match named(&mark.repository, &mark.branch) {
        Some(change) => Ok(Request::UnmarkViewed {
            change,
            path: mark.path,
        }),
        None => Err(api::MarkViewedError::UnknownChange {
            repository: mark.repository,
            branch: mark.branch,
        }),
    }
}

/// The state of a change that is `head`, compared with `base`. `None` when one of them is no commit.
fn range(head: &str, base: &str) -> Option<CommitRange> {
    Some(CommitRange {
        base: CommitId::new(base).ok()?,
        head: CommitId::new(head).ok()?,
    })
}

/// The change of `branch` of `repository`. `None` when the branch is none that git has.
fn named(repository: &Repository, branch: &str) -> Option<ChangeId> {
    Some(ChangeId {
        repository: repository.clone(),
        branch: BranchName::new(branch).ok()?,
    })
}

/// The branches that `check-pull-requests` names.
pub(crate) fn branches_to_check(
    check: api::CheckPullRequests,
) -> Result<Vec<ChangeId>, api::CheckPullRequestsError> {
    check
        .branches
        .into_iter()
        .map(|asked| match BranchName::new(&asked.branch) {
            Ok(branch) => Ok(ChangeId {
                repository: asked.repository,
                branch,
            }),
            Err(_) => Err(api::CheckPullRequestsError::InvalidBranch {
                branch: asked.branch,
            }),
        })
        .collect()
}

pub(crate) fn checked_branch(checked: &CheckedBranch) -> api::CheckedBranch {
    api::CheckedBranch {
        repository: checked.change.repository.clone(),
        branch: checked.change.branch.to_string(),
        pull_request: match &checked.pull_request {
            CheckedPullRequest::Merged { number } => api::CheckedPullRequest::Merged {
                number: number.get(),
            },
            CheckedPullRequest::Open { number } => api::CheckedPullRequest::Open {
                number: number.get(),
            },
            CheckedPullRequest::Closed { number } => api::CheckedPullRequest::Closed {
                number: number.get(),
            },
            CheckedPullRequest::NoPullRequest => api::CheckedPullRequest::None,
            CheckedPullRequest::NotAnswered { error } => api::CheckedPullRequest::NotAnswered {
                error: forge_error(error),
            },
            CheckedPullRequest::NoForge => api::CheckedPullRequest::NoForge,
        },
    }
}

pub(crate) fn head(unread: api::Unread) -> ChangeHead {
    match unread {
        api::Unread::Pushed => ChangeHead::Pushed,
        api::Unread::Local => ChangeHead::Local,
    }
}

pub(crate) fn unread(head: ChangeHead) -> api::Unread {
    match head {
        ChangeHead::Pushed => api::Unread::Pushed,
        ChangeHead::Local => api::Unread::Local,
    }
}

pub(crate) fn change_name(change: &ChangeId, unread: ChangeHead) -> api::ChangeName {
    api::ChangeName {
        repository: change.repository.clone(),
        branch: change.branch.to_string(),
        unread: self::unread(unread),
    }
}

pub(crate) fn content(content: &ChangeContent) -> api::ChangeContent {
    api::ChangeContent {
        summary: summary(&content.summary),
        content: content::content(content.on_forge.as_ref()),
        heads: heads(&content.heads),
        state: content.state.map(read_state),
        last_verdict: content.last_verdict.as_ref().map(last_verdict),
        files: files(&content.files, content.fetched_at, &content.marks),
        threads: crate::drafts::threads(&content.threads),
    }
}

fn last_verdict(now: &VerdictNow) -> api::LastVerdict {
    api::LastVerdict {
        verdict: verdict(now.last.verdict),
        head: now.last.head.to_string(),
        at: now.last.at,
        since: match now.since {
            SinceVerdict::Nothing => api::SinceVerdict::Nothing,
            SinceVerdict::Commits { new } => api::SinceVerdict::Commits { new },
        },
    }
}

pub(crate) fn verdict(verdict: Verdict) -> api::Verdict {
    match verdict {
        Verdict::Comment => api::Verdict::Comment,
        Verdict::Approve => api::Verdict::Approve,
        Verdict::RequestChanges => api::Verdict::RequestChanges,
    }
}

fn heads(heads: &ChangeHeads) -> api::Heads {
    let at = |head: &HeadAt| api::HeadAt {
        commit: head.commit.to_string(),
        at: head.at,
    };
    api::Heads {
        local: heads.local.as_ref().map(at),
        pushed: heads.pushed.as_ref().map(at),
    }
}

fn read_state(state: ReadState) -> api::ReadState {
    match state {
        ReadState::Read => api::ReadState::Read,
        ReadState::Unread { new } => api::ReadState::Unread { new },
    }
}

pub(crate) fn content_change(update: &ChangeUpdate) -> api::ContentChange {
    match update {
        ChangeUpdate::Summary(now) => {
            api::ContentChange::PullRequestChanged(Box::new(summary(now)))
        }
        ChangeUpdate::OnForge { now, last } => {
            let now = content::content_now(now.as_ref(), *last);
            api::ContentChange::ContentChanged(Box::new(now))
        }
        ChangeUpdate::Files {
            files,
            fetched_at,
            marks,
        } => api::ContentChange::FilesChanged(self::files(files, *fetched_at, marks)),
        ChangeUpdate::FilesMarked {
            at,
            fetched_at,
            marks,
        } => api::ContentChange::FilesMarked(api::FilesMarked {
            head: at.head.to_string(),
            base: at.base.to_string(),
            fetched_at: *fetched_at,
            marks: file_marks(marks),
        }),
        ChangeUpdate::Heads {
            heads,
            state,
            last_verdict,
        } => api::ContentChange::HeadsChanged(api::HeadsNow {
            heads: self::heads(heads),
            state: state.map(read_state),
            last_verdict: last_verdict.as_ref().map(self::last_verdict),
        }),
        ChangeUpdate::Threads(now) => api::ContentChange::ThreadsChanged {
            threads: crate::drafts::threads(now),
        },
        ChangeUpdate::Left => api::ContentChange::Left,
    }
}

fn files(
    files: &ChangeFiles,
    fetched_at: Option<Timestamp>,
    marks: &FileMarks,
) -> api::ChangeFiles {
    match files {
        ChangeFiles::NoPullRequest => api::ChangeFiles::NoPullRequest,
        ChangeFiles::NoBase { head } => api::ChangeFiles::NoBase {
            head: head.to_string(),
        },
        ChangeFiles::Fetching { head } => api::ChangeFiles::Fetching {
            head: head.to_string(),
        },
        ChangeFiles::TooLarge { head } => api::ChangeFiles::TooLarge {
            head: head.to_string(),
        },
        ChangeFiles::Ready(at_head) => {
            api::ChangeFiles::Ready(files_at_head(at_head, fetched_at, marks))
        }
        ChangeFiles::Unavailable { head, error } => api::ChangeFiles::Unavailable {
            head: head.to_string(),
            reason: match error {
                FetchError::Unreachable => api::FetchFailure::Unreachable,
                FetchError::NoLogin => api::FetchFailure::NoLogin,
                FetchError::RefNotFound => api::FetchFailure::RefNotFound,
                FetchError::HeadNotFound => api::FetchFailure::HeadNotFound,
                FetchError::NotConfigured => api::FetchFailure::NotConfigured,
                FetchError::NoMergeBase => api::FetchFailure::NoMergeBase,
                FetchError::Failed => api::FetchFailure::Failed,
                FetchError::SwitchedOff => api::FetchFailure::SwitchedOff,
            },
        },
    }
}

fn files_at_head(
    at_head: &FilesAtHead,
    fetched_at: Option<Timestamp>,
    marks: &FileMarks,
) -> api::FilesAtHead {
    api::FilesAtHead {
        head: at_head.range.head.to_string(),
        base: at_head.range.base.to_string(),
        commits: at_head.commits.iter().map(commit).collect(),
        files: at_head.files.iter().map(changed_file).collect(),
        fetched_at,
        marks: file_marks(marks),
    }
}

fn file_marks(marks: &FileMarks) -> api::FileMarks {
    api::FileMarks {
        since: match &marks.since {
            SinceSeen::NeverSeen => api::SinceSeen::NeverSeen,
            SinceSeen::Lost => api::SinceSeen::Lost,
            SinceSeen::Comparing => api::SinceSeen::Comparing,
            SinceSeen::Compared(since) => api::SinceSeen::Compared {
                files: since.files.iter().map(file_since).collect(),
                left: since.left.clone(),
            },
        },
        viewed: marks.viewed.iter().cloned().collect(),
    }
}

fn file_since(since: &FileSince) -> api::FileSince {
    let runs = |runs: &[LineRange]| {
        let runs = runs.iter().map(|run| api::LineRange {
            start: run.start,
            count: run.count,
        });
        runs.collect()
    };
    match since {
        FileSince::Same => api::FileSince::Same,
        FileSince::New(lines) => api::FileSince::New {
            added: runs(&lines.added),
            removed: runs(&lines.removed),
        },
    }
}

fn commit(commit: &Commit) -> api::Commit {
    api::Commit {
        id: commit.id.to_string(),
        title: commit.title.clone(),
        author: commit.author.clone(),
        authored_at: commit.authored_at,
    }
}

fn changed_file(file: &ChangedFile) -> api::ChangedFile {
    let (status, old_path) = match &file.status {
        FileStatus::Added => (api::FileStatus::Added, None),
        FileStatus::Deleted => (api::FileStatus::Deleted, None),
        FileStatus::Modified => (api::FileStatus::Modified, None),
        FileStatus::Renamed { from } => (api::FileStatus::Renamed, Some(from.clone())),
        FileStatus::Copied { from } => (api::FileStatus::Copied, Some(from.clone())),
    };
    api::ChangedFile {
        path: file.path.clone(),
        old_path,
        status,
        binary: file.binary,
        added: file.added,
        removed: file.removed,
        patch: file.patch.clone(),
    }
}

fn summary(summary: &ChangeSummary) -> api::ChangeSummary {
    api::ChangeSummary {
        base: summary.base.as_ref().map(ToString::to_string),
        pull_request: summary.pull_request.as_ref().map(pull_request),
        stack: summary.stack.as_ref().map(stack_place),
        stack_changes: summary.stack_changes.iter().map(stacked).collect(),
        forge: summary.forge.as_ref().map(source),
    }
}

/// `None` for checks that the forge did not say, which are not the same as no checks.
fn checks(checks: Checks) -> Option<api::Checks> {
    match checks {
        Checks::Counted(counts) => Some(api::Checks {
            passed: counts.passed,
            failed: counts.failed,
            running: counts.running,
        }),
        Checks::NotSaid => None,
    }
}

fn stacked(change: &StackedChange) -> api::StackedChange {
    let pull_request = change.pull_request.as_ref();
    api::StackedChange {
        branch: change.branch.to_string(),
        pull_request: pull_request.map(|it| api::StackedPullRequest {
            number: it.number.get(),
            title: it.title.clone(),
            draft: it.draft,
            checks: checks(it.checks),
        }),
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
        kind: match source.kind {
            SourceKind::Checkouts { looked } => api::SourceKind::Rows {
                looked: match looked {
                    Looked::NotEverywhere => api::Looked::NotEverywhere,
                    Looked::WhereItCould => api::Looked::WhereItCould,
                    Looked::Everywhere => api::Looked::Everywhere,
                },
            },
            SourceKind::Forge => api::SourceKind::Forge,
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
        FeedError::ProgramMissing { program } => api::ForgeError::ProgramMissing {
            program: program.clone(),
        },
        FeedError::SwitchedOff => api::ForgeError::SwitchedOff,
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
        full_title: row.full_title.clone(),
        folders: row.folders.clone(),
        state: row.state.map(read_state),
        answered: u32::try_from(row.answered).unwrap_or(u32::MAX),
        last_verdict: row.last_verdict.as_ref().map(last_verdict),
        adoption: row.adoption.map(|adoption| match adoption {
            Adoption::NotAdopted => api::Adoption::NotAdopted,
        }),
        can_join: row.can_join.clone(),
        badges: row.badges.clone(),
        attachments: row.attachments.iter().map(attachment).collect(),
        children: row.children.iter().map(self::row).collect(),
        changed_at: row.changed_at,
    }
}

fn attachment(attachment: &Attachment) -> api::Attachment {
    match attachment {
        Attachment::Session { id, name } => api::Attachment::Session {
            id: id.clone(),
            name: Some(name.clone()),
        },
        Attachment::Worktree { path } => api::Attachment::Worktree {
            path: path.to_string_lossy().into_owned(),
        },
        Attachment::Branch { change, base } => api::Attachment::Branch {
            repository: change.repository.clone(),
            branch: change.branch.to_string(),
            base: base.as_ref().map(ToString::to_string),
        },
        Attachment::PullRequest { summary, code } => {
            api::Attachment::PullRequest(api::PullRequest {
                code: code.clone(),
                ..pull_request(summary)
            })
        }
        Attachment::MergedPullRequest {
            number,
            code,
            checkout,
            details,
        } => api::Attachment::MergedPullRequest {
            number: number.get(),
            code: code.clone(),
            checkout: match checkout {
                CheckoutAt::MergedCommit => api::CheckoutAt::MergedCommit,
                CheckoutAt::AnotherCommit => api::CheckoutAt::AnotherCommit,
            },
            details: details.as_ref().map(|details| api::MergedDetails {
                title: details.title.clone(),
                base: details.base.to_string(),
                url: details.url.clone(),
            }),
        },
        Attachment::UnmergedPullRequest { unmerged, code } => {
            api::Attachment::UnmergedPullRequest {
                number: unmerged.number.get(),
                code: code.clone(),
                state: match unmerged.state {
                    UnmergedState::Open => api::UnmergedState::Open,
                    UnmergedState::Draft => api::UnmergedState::Draft,
                    UnmergedState::Closed => api::UnmergedState::Closed,
                },
                title: unmerged.title.clone(),
                base: unmerged.base.to_string(),
                url: unmerged.url.clone(),
            }
        }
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
        code: None,
        title: pull_request.title.clone(),
        author: pull_request.author.clone(),
        draft: pull_request.draft,
        head_commit: pull_request.head_commit.to_string(),
        checks: checks(pull_request.checks),
        updated_at: pull_request.updated_at,
        url: pull_request.url.clone(),
        concern: pull_request.concern.map(|concern| match concern {
            Concern::OpenedByMe => api::Concern::OpenedByMe,
            Concern::AsksMyReview => api::Concern::AsksMyReview,
        }),
    }
}

#[cfg(test)]
mod tests {
    use komrade_review::{CheckCounts, PullRequestNumber, StackedPullRequest};

    use super::*;

    #[test]
    fn checks_that_a_forge_did_not_say_of_a_change_in_a_stack_are_not_said_to_be_none() {
        let in_a_stack = |checks| StackedChange {
            branch: BranchName::new("feature/one").expect("a branch"),
            pull_request: Some(StackedPullRequest {
                number: PullRequestNumber::new(1).expect("a number"),
                title: "the change of feature/one".to_owned(),
                draft: false,
                checks,
            }),
        };
        let said = |checks| {
            stacked(&in_a_stack(checks))
                .pull_request
                .map(|it| it.checks)
        };

        assert_eq!(said(Checks::NotSaid), Some(None));
        let none = Checks::Counted(CheckCounts::default());
        assert_eq!(said(none), Some(Some(api::Checks::default())));
    }

    #[test]
    fn what_a_head_has_at_a_path_is_said_by_its_kind_or_why_it_was_not_read() {
        const HEAD: &str = "1111111111111111111111111111111111111111";
        const OTHER: &str = "2222222222222222222222222222222222222222";
        let path = || "src/lib.rs".to_owned();

        for (read, said) in [
            (
                Ok(Some(FileAtHead::Text("one\n".to_owned()))),
                Ok(api::FileAtHead::Text {
                    text: api::FileText::new("one\n"),
                }),
            ),
            (
                Ok(Some(FileAtHead::Binary { bytes: 5120 })),
                Ok(api::FileAtHead::Binary { bytes: 5120 }),
            ),
            (
                Ok(Some(FileAtHead::TooLarge { bytes: 9_000_000 })),
                Ok(api::FileAtHead::TooLarge {
                    bytes: 9_000_000,
                    most: FileAtHead::MOST_BYTES,
                }),
            ),
            (
                Ok(Some(FileAtHead::SymbolicLink {
                    target: "../other".to_owned(),
                })),
                Ok(api::FileAtHead::SymbolicLink {
                    target: "../other".to_owned(),
                }),
            ),
            (
                Ok(Some(FileAtHead::Submodule {
                    commit: OTHER.to_owned(),
                })),
                Ok(api::FileAtHead::Submodule {
                    commit: OTHER.to_owned(),
                }),
            ),
            (
                Ok(None),
                Err(api::ReadFileError::NoSuchFile { path: path() }),
            ),
            (
                Err(ReadError::NotFetched),
                Err(api::ReadFileError::NotHeld {
                    head: HEAD.to_owned(),
                }),
            ),
            (
                Err(ReadError::Failed),
                Err(api::ReadFileError::NotRead {
                    reason: "review's clone of the repository could not be read".to_owned(),
                }),
            ),
        ] {
            let head = CommitId::new(HEAD).expect("a commit");
            assert_eq!(file_at_head(read, &head, path()), said);
        }
    }
}
