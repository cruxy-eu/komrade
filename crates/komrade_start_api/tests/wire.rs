//! The JSON of starting a workspace with its session, fixed.

use std::fmt::Debug;

use komrade_control_api::{AnyOperation, OperationRequest};
use komrade_sessions_api::StartSessionError;
use komrade_start_api::{
    Runs, StartOperation, StartWithSessionError, StartWorkspaceWithSession, StartedWithSession,
};
use komrade_workspaces_api::StartWorkspaceError;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// The value that `json` is, which is written as just that again.
fn read<T: DeserializeOwned + Serialize>(json: &Value) -> T {
    let read: T = serde_json::from_value(json.clone()).expect("read");
    assert_eq!(&serde_json::to_value(&read).expect("written"), json);
    read
}

fn is_written_as<T: DeserializeOwned + Serialize + PartialEq + Debug>(value: &T, json: &Value) {
    assert_eq!(&read::<T>(json), value);
}

fn workspace() -> Value {
    json!({
        "address": "kp/fix-inbox",
        "title": "Fix the inbox",
        "prompt": "Fix the inbox",
        "placement": "anywhere",
        "machine": "laptop",
        "directory": "/git/kp/fix-inbox",
        "repositories": [],
        "worktrees": [],
    })
}

fn session() -> Value {
    json!({
        "id": "a1b2c3d4",
        "place": { "kind": "workspace", "workspace": "kp/fix-inbox" },
        "name": "claude",
        "terminal": "kp/fix-inbox/claude",
        "state": "live",
        "directory": "/git/kp/fix-inbox",
        "started_at": "2026-12-30T09:00:00Z",
    })
}

#[test]
fn what_is_asked_is_a_workspace_and_what_its_session_runs() {
    let start = json!({ "project": "kp", "prompt": "Fix the inbox", "placement": "anywhere" });
    let agent = json!({ "cli": "claude", "model": "opus", "message": "Fix the inbox" });

    for runs in [
        json!({ "kind": "shell" }),
        json!({ "kind": "command", "command": "just test" }),
        json!({ "kind": "agent", "agent": agent }),
    ] {
        let asked = StartWorkspaceWithSession {
            workspace: read(&start),
            runs: read::<Runs>(&runs),
        };
        let json = json!({
            "operation": "start-workspace-with-session",
            "workspace": start,
            "runs": runs,
        });

        let written = serde_json::to_value(OperationRequest::new(&asked)).expect("written");
        assert_eq!(written, json);
        let read: StartOperation = serde_json::from_value(json).expect("read");
        assert_eq!(read, StartOperation::StartWorkspaceWithSession(asked));
    }
    assert_eq!(StartOperation::NAMES, ["start-workspace-with-session"]);
}

#[test]
fn the_answer_has_the_workspace_and_its_session() {
    is_written_as(
        &StartedWithSession {
            workspace: read(&workspace()),
            session: read(&session()),
        },
        &json!({ "workspace": workspace(), "session": session() }),
    );
}

#[test]
fn an_error_says_which_step_failed_and_why_in_the_words_of_its_feature() {
    let not_made = StartWorkspaceError::NoRepository {
        project: "kp".parse().expect("a project name"),
    };
    let not_started = StartSessionError::AgentNotStarted {
        id: "a1b2c3d4".into(),
        reason: "`claude` is not there".into(),
    };
    let words = [not_made.to_string(), not_started.to_string()];

    let not_made = StartWithSessionError::NotMade {
        error: Box::new(not_made),
    };
    let not_started = StartWithSessionError::SessionNotStarted {
        workspace: Box::new(read(&workspace())),
        error: not_started,
    };

    is_written_as(
        &not_made,
        &json!({ "error": "not-made", "why": { "error": "no-repository", "project": "kp" } }),
    );
    is_written_as(
        &not_started,
        &json!({
            "error": "session-not-started",
            "workspace": workspace(),
            "why": {
                "error": "agent-not-started",
                "id": "a1b2c3d4",
                "reason": "`claude` is not there",
            },
        }),
    );
    let nowhere = StartWithSessionError::NoDirectory {
        workspace: Box::new(read(&workspace())),
    };
    is_written_as(
        &nowhere,
        &json!({ "error": "no-directory", "workspace": workspace() }),
    );
    assert_eq!(not_made.to_string(), words[0]);
    assert_eq!(
        not_started.to_string(),
        format!(
            "the workspace `kp/fix-inbox` is there, but its session did not start as asked: {}",
            words[1]
        )
    );
}
