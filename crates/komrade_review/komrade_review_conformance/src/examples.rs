use chrono::TimeDelta;
use komrade_review::{
    BranchName, ChangeId, ChangeMarks, CheckState, Checks, CommitId, CommitRange, Concern,
    FetchSource, ForgeCheck, ForgeChecks, ForgeContent, ForgeStack, ForgeVerdict, Happened,
    ItemText, LongText, PatchHash, PullRequestNumber, PullRequestSummary, Pushed, Shown, Timeline,
    TimelineEntry, Timestamp,
};

pub(crate) fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).expect("a commit")
}

pub(crate) fn change(branch: &str) -> ChangeId {
    ChangeId {
        repository: "example.com/acme/widgets".parse().expect("a repository"),
        branch: BranchName::new(branch).expect("a branch"),
    }
}

/// A moment with more than a clock shows, because one comes back as it was.
pub(crate) fn moment(minutes: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH
        + TimeDelta::days(20_000)
        + TimeDelta::minutes(minutes)
        + TimeDelta::nanoseconds(123_456_789)
}

/// What a forge can say of a pull request in full: each kind of entry, and each value that one can hold.
pub fn content() -> ForgeContent {
    let head = commit('1');
    let check = |state| ForgeCheck {
        name: "CI / test".into(),
        state,
        url: Some("https://example.com/checks".into()),
    };
    let review = |verdict| Happened::Review {
        verdict,
        text: LongText::whole("Good."),
        comments: 2,
        url: "https://example.com/r".into(),
    };
    let what = [
        Happened::Push {
            head: None,
            how: Pushed::Added,
        },
        Happened::Push {
            head: Some(head.clone()),
            how: Pushed::Replaced,
        },
        Happened::Commit {
            commit: head.clone(),
            title: LongText::whole("Stop it"),
        },
        Happened::Comment {
            text: LongText {
                text: ItemText::new("Why"),
                shown: Shown::Cut,
            },
            url: "https://example.com/c".into(),
        },
        review(ForgeVerdict::Commented),
        review(ForgeVerdict::Approved),
        review(ForgeVerdict::RequestedChanges),
        review(ForgeVerdict::Dismissed),
        Happened::Merge {
            commit: Some(head.clone()),
        },
    ];
    let entries = what.into_iter().map(|what| TimelineEntry {
        by: Some("ada".into()),
        at: "2026-12-30T09:00:00Z".parse().expect("a moment"),
        what,
    });
    ForgeContent {
        head_commit: head,
        description: LongText::whole("It stops."),
        checks: ForgeChecks::Known {
            checks: vec![
                check(CheckState::Passed),
                check(CheckState::Failed),
                ForgeCheck {
                    url: None,
                    ..check(CheckState::Running)
                },
            ],
            left_out: 3,
        },
        timeline: Timeline {
            entries: entries.collect(),
            left_out: 4,
        },
    }
}

/// Marks of the change of `branch` with every part that they can have, read up to the commit of `read`.
pub(crate) fn marks(branch: &str, read: char) -> ChangeMarks {
    let seen = CommitRange {
        base: commit('0'),
        head: commit(read),
    };
    let viewed = [("src/lib.rs".to_owned(), PatchHash::of("a patch"))];
    ChangeMarks::new(change(branch), Some(commit(read)), Some(moment(0)))
        .with_seen(Some(seen))
        .with_viewed(viewed.into())
}

/// A pull request on the forge of `host` with nothing that a forge may leave out.
pub(crate) fn pull_request(host: &str, number: u64) -> PullRequestSummary {
    let repository = format!("{host}/acme/widgets");
    PullRequestSummary {
        repository: repository.parse().expect("a repository"),
        number: PullRequestNumber::new(number).expect("a number"),
        title: format!("change {number}"),
        author: "ada".to_owned(),
        draft: false,
        head: BranchName::new(&format!("feature/{number}")).expect("a branch"),
        head_commit: commit('1'),
        base: BranchName::new("main").expect("a branch"),
        from_fork: false,
        checks: Checks::default(),
        updated_at: moment(0),
        url: format!("https://{repository}/pull/{number}"),
        concern: None,
        fetch: FetchSource {
            address: format!("https://{repository}.git"),
            head_ref: format!("refs/pull/{number}/head"),
        },
        stack: None,
    }
}

/// A pull request with every part that a summary can hold.
pub(crate) fn whole_pull_request(host: &str, number: u64) -> PullRequestSummary {
    PullRequestSummary {
        draft: true,
        from_fork: true,
        checks: Checks {
            passed: 3,
            failed: 1,
            running: 2,
        },
        concern: Some(Concern::OpenedByMe),
        stack: Some(ForgeStack {
            id: "stack-7".to_owned(),
            position: 2,
            size: 3,
        }),
        ..pull_request(host, number)
    }
}
