//! What each forge last said, kept in the database file of a workspace and read back by the next opening of it.

use std::path::{Path, PathBuf};

use chrono::{TimeDelta, TimeZone};
use komrade_review::{
    BranchName, Checks, CommitId, Concern, FeedError, FetchSource, ForgeHost, ForgeStack,
    KnownPullRequests, KnownPullRequestsStore, PullRequestNumber, PullRequestSummary, ReviewStores,
    SourceStatus, Timestamp,
};
use komrade_workspace_sqlite::{OpenWorkspaceError, SqliteWorkspace};
use tempfile::TempDir;

const FORGE: &str = "example.com";
const ANOTHER_FORGE: &str = "elsewhere.example";

/// The moment a forge delivered.
fn delivered_at() -> Timestamp {
    chrono::Utc
        .with_ymd_and_hms(2026, 11, 30, 9, 2, 0)
        .single()
        .expect("a moment")
}

fn forge(host: &str) -> ForgeHost {
    ForgeHost::new(host).expect("a host")
}

/// An open pull request of `acme/widgets` on the forge of `host`, with nothing that a forge may leave out.
fn pull_request(host: &str, number: u64) -> PullRequestSummary {
    let repository = format!("{host}/acme/widgets");
    PullRequestSummary {
        repository: repository.parse().expect("a repository"),
        number: PullRequestNumber::new(number).expect("a pull request number"),
        title: format!("change {number}"),
        author: "someone".to_owned(),
        draft: false,
        head: BranchName::new(&format!("feature/{number}")).expect("a branch name"),
        head_commit: CommitId::new(&"1".repeat(40)).expect("a commit"),
        base: BranchName::new("main").expect("a branch name"),
        from_fork: false,
        checks: Checks::default(),
        updated_at: delivered_at() - TimeDelta::hours(1),
        url: format!("https://{repository}/pull/{number}"),
        concern: None,
        fetch: FetchSource {
            address: format!("https://{repository}.git"),
            head_ref: format!("refs/pull/{number}/head"),
        },
        stack: None,
    }
}

/// A draft of mine from a fork, in a stack, whose checks stand in every way: every part that a summary can hold.
fn pull_request_with_everything(host: &str, number: u64) -> PullRequestSummary {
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

/// What the forge of `host` delivered at [`delivered_at`].
fn delivered(host: &str, pull_requests: Vec<PullRequestSummary>) -> KnownPullRequests {
    KnownPullRequests::new(
        forge(host),
        pull_requests,
        SourceStatus::Current { at: delivered_at() },
    )
}

/// The database file of a workspace that nothing has opened yet, in a directory of its own.
fn new_database() -> (TempDir, PathBuf) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let database = directory.path().join("workspace.db");
    (directory, database)
}

async fn open(database: &Path) -> SqliteWorkspace {
    SqliteWorkspace::open(database)
        .await
        .expect("the workspace opens")
}

/// Every root that the workspace keeps, by the host of its forge.
async fn kept(workspace: &SqliteWorkspace) -> Vec<KnownPullRequests> {
    let mut known = workspace
        .known_pull_requests()
        .load()
        .await
        .expect("the roots load");
    known.sort_by(|one, other| one.host().cmp(other.host()));
    known
}

#[tokio::test]
async fn what_a_forge_last_said_is_there_when_the_workspace_is_opened_again() {
    let (_directory, database) = new_database();
    let said = delivered(
        FORGE,
        vec![
            pull_request(FORGE, 1),
            pull_request_with_everything(FORGE, 2),
        ],
    );
    {
        let workspace = open(&database).await;
        workspace
            .known_pull_requests()
            .save(&said)
            .await
            .expect("the root is saved");
    }

    let opened_again = open(&database).await;

    assert_eq!(kept(&opened_again).await, [said]);
}

#[tokio::test]
async fn a_new_workspace_is_made_with_its_directory_and_holds_nothing() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let database = directory.path().join("data").join("workspace.db");

    let workspace = open(&database).await;

    assert_eq!(kept(&workspace).await, []);
    assert!(database.is_file());
}

#[tokio::test]
async fn a_save_replaces_the_root_of_its_forge_whole_and_leaves_the_root_of_another_forge() {
    let (_directory, database) = new_database();
    let workspace = open(&database).await;
    let store = workspace.known_pull_requests();
    let elsewhere = delivered(ANOTHER_FORGE, vec![pull_request(ANOTHER_FORGE, 7)]);
    let before = delivered(FORGE, vec![pull_request(FORGE, 1), pull_request(FORGE, 2)]);
    let after = delivered(FORGE, vec![pull_request(FORGE, 3)]);
    store.save(&elsewhere).await.expect("the root is saved");
    store.save(&before).await.expect("the root is saved");

    store.save(&after).await.expect("the root is saved");

    assert_eq!(kept(&workspace).await, [elsewhere, after]);
}

#[tokio::test]
async fn how_the_last_question_ended_is_kept_with_what_was_delivered() {
    let (_directory, database) = new_database();
    let workspace = open(&database).await;
    let since = delivered_at() + TimeDelta::minutes(1);
    let endings = [
        SourceStatus::Waiting,
        SourceStatus::Current { at: delivered_at() },
        SourceStatus::Old {
            since,
            error: FeedError::NotSignedIn,
        },
        SourceStatus::Old {
            since,
            error: FeedError::AskedToWait {
                until: since + TimeDelta::minutes(10),
            },
        },
        SourceStatus::Old {
            since,
            error: FeedError::Unreachable {
                reason: "connection refused".to_owned(),
            },
        },
    ];

    for ending in endings {
        let known = KnownPullRequests::new(forge(FORGE), [pull_request(FORGE, 1)], ending);
        workspace
            .known_pull_requests()
            .save(&known)
            .await
            .expect("the root is saved");

        assert_eq!(kept(&workspace).await, [known]);
    }
}

#[tokio::test]
async fn a_root_that_is_removed_is_not_loaded_and_removing_one_that_is_not_kept_changes_nothing() {
    let (_directory, database) = new_database();
    let workspace = open(&database).await;
    let store = workspace.known_pull_requests();
    let stays = delivered(ANOTHER_FORGE, vec![pull_request(ANOTHER_FORGE, 7)]);
    store.save(&stays).await.expect("the root is saved");
    store
        .save(&delivered(FORGE, vec![pull_request(FORGE, 1)]))
        .await
        .expect("the root is saved");

    store.remove(&forge(FORGE)).await.expect("it is removed");
    store
        .remove(&forge(FORGE))
        .await
        .expect("nothing to remove is no failure");

    assert_eq!(kept(&workspace).await, [stays]);
}

#[tokio::test]
async fn a_workspace_is_not_opened_where_its_directory_cannot_be_made() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let a_file = directory.path().join("data");
    std::fs::write(&a_file, "a file where the directory would be").expect("the file is written");

    let opened = SqliteWorkspace::open(a_file.join("workspace.db")).await;

    assert_eq!(
        opened.err().as_deref(),
        Some(&OpenWorkspaceError::NoDirectory)
    );
}

#[tokio::test]
async fn a_file_that_is_no_database_is_not_opened_as_a_workspace() {
    let (_directory, database) = new_database();
    let not_a_database = "this is a text file, and no database\n".repeat(200);
    std::fs::write(&database, &not_a_database).expect("the file is written");

    let opened = SqliteWorkspace::open(&database).await;

    assert!(opened.is_err());
    assert_eq!(
        std::fs::read_to_string(&database).expect("the file is still there"),
        not_a_database
    );
}
