//! The JSON of workspaces on the control plane, fixed.

use komrade_control_api::{AnyOperation, OperationRequest};
use komrade_workspaces_api::{
    AdoptWorktree, AdoptWorktreeError, ArchiveWorkspace, Consent, Contents, Discovered,
    EndWorkspaceError, Ended, FactoryStatus, FactoryTree, FirstSession, Folder, MergedAt,
    MergedWorktree, NestedRepository, NestedWork, Placement, RemoveWorkspace, StartWorkspace,
    StartWorkspaceError, ToGiveUp, Tree, TreeChange, Unfinished, UnfinishedWork, Unknown,
    WorkToLose, Workspace, WorkspaceRepository, WorkspacesOperation, Worktree, WorktreeKind,
};
use serde_json::json;

fn factory(name: &str, status: FactoryStatus, contents: Contents) -> FactoryTree {
    FactoryTree {
        name: name.parse().expect("a factory name"),
        status,
        contents,
    }
}

fn worktree(path: &str, kind: WorktreeKind, branch: &str) -> Worktree {
    Worktree {
        path: path.into(),
        kind,
        repository: Some("github.com/cymo-eu/kp".parse().expect("a repository")),
        branch: Some(branch.parse().expect("a branch")),
    }
}

fn authz() -> Workspace {
    Workspace {
        address: "kp/0.19/authz".parse().expect("an address"),
        title: "Fix authz".into(),
        prompt: Some("Fix authz".into()),
        placement: Placement::Anywhere,
        machine: "laptop".parse().expect("a machine name"),
        directory: Some("/git/kp/0.19/authz".into()),
        parent: Some("kp/main".parse().expect("an address")),
        first_session: Some(FirstSession::Shell),
        repositories: vec![WorkspaceRepository {
            repository: "github.com/cymo-eu/kp".parse().expect("a repository"),
            branches: vec!["authz".parse().expect("a branch")],
            base: Some("main".parse().expect("a branch")),
        }],
        worktrees: vec![worktree(
            "/git/kp/0.19/authz",
            WorktreeKind::Linked,
            "authz",
        )],
        archived_at: None,
        unfinished: None,
    }
}

#[test]
fn the_tree_is_its_factories_with_their_folders_and_what_is_outside() {
    let tree = Tree {
        factories: vec![
            factory(
                "gmq",
                FactoryStatus::Unavailable {
                    reason: "the disk is full".into(),
                },
                Contents::default(),
            ),
            factory(
                "kp",
                FactoryStatus::Ready,
                Contents {
                    workspaces: vec![],
                    discovered: vec![Discovered {
                        worktree: worktree("/git/kp/main", WorktreeKind::Clone, "main"),
                        proposed: Some("kp/main".parse().expect("an address")),
                    }],
                    folders: vec![Folder {
                        name: "0.19".parse().expect("a folder name"),
                        contents: Contents {
                            workspaces: vec![authz()],
                            ..Contents::default()
                        },
                    }],
                },
            ),
        ],
        outside: vec![Worktree {
            path: "/git/notes".into(),
            kind: WorktreeKind::Clone,
            repository: None,
            branch: None,
        }],
    };

    let written = serde_json::to_value(&tree).expect("written");

    assert_eq!(
        written,
        json!({
            "factories": [
                {
                    "name": "gmq",
                    "status": "unavailable",
                    "reason": "the disk is full",
                    "workspaces": [],
                    "discovered": [],
                    "folders": [],
                },
                {
                    "name": "kp",
                    "status": "ready",
                    "workspaces": [],
                    "discovered": [{
                        "path": "/git/kp/main",
                        "kind": "clone",
                        "repository": "github.com/cymo-eu/kp",
                        "branch": "main",
                        "proposed": "kp/main",
                    }],
                    "folders": [{
                        "name": "0.19",
                        "workspaces": [{
                            "address": "kp/0.19/authz",
                            "title": "Fix authz",
                            "prompt": "Fix authz",
                            "placement": "anywhere",
                            "machine": "laptop",
                            "directory": "/git/kp/0.19/authz",
                            "parent": "kp/main",
                            "first_session": "shell",
                            "repositories": [{
                                "repository": "github.com/cymo-eu/kp",
                                "branches": ["authz"],
                                "base": "main",
                            }],
                            "worktrees": [{
                                "path": "/git/kp/0.19/authz",
                                "kind": "linked",
                                "repository": "github.com/cymo-eu/kp",
                                "branch": "authz",
                            }],
                        }],
                        "discovered": [],
                        "folders": [],
                    }],
                },
            ],
            "outside": [{ "path": "/git/notes", "kind": "clone" }],
        })
    );
    assert_eq!(serde_json::from_value::<Tree>(written).expect("read"), tree);
}

#[test]
fn an_adopted_workspace_that_is_archived_and_unfinished_says_so() {
    let archived = Workspace {
        prompt: None,
        placement: Placement::Machine("laptop".parse().expect("a machine name")),
        directory: None,
        parent: None,
        first_session: None,
        repositories: vec![],
        worktrees: vec![],
        archived_at: Some("2026-12-22T09:00:00Z".parse().expect("a moment")),
        unfinished: Some(Unfinished {
            work: UnfinishedWork::Archiving,
            reason: Some("`/git/kp/0.19/authz` is locked".into()),
        }),
        ..authz()
    };

    let written = serde_json::to_value(&archived).expect("written");

    assert_eq!(
        written,
        json!({
            "address": "kp/0.19/authz",
            "title": "Fix authz",
            "placement": { "machine": "laptop" },
            "machine": "laptop",
            "repositories": [],
            "worktrees": [],
            "archived_at": "2026-12-22T09:00:00Z",
            "unfinished": { "work": "archiving", "reason": "`/git/kp/0.19/authz` is locked" },
        })
    );
    assert_eq!(
        serde_json::from_value::<Workspace>(written).expect("read"),
        archived
    );
}

#[test]
fn a_change_of_the_tree_says_which_part_it_is_about() {
    let changed = TreeChange::FactoryChanged {
        factory: factory("kp", FactoryStatus::Reading, Contents::default()),
    };
    let removed = TreeChange::FactoryRemoved {
        name: "gmq".parse().expect("a factory name"),
    };
    let outside = TreeChange::OutsideChanged { worktrees: vec![] };

    for (change, json) in [
        (
            changed,
            json!({
                "change": "factory-changed",
                "factory": {
                    "name": "kp",
                    "status": "reading",
                    "workspaces": [],
                    "discovered": [],
                    "folders": [],
                },
            }),
        ),
        (
            removed,
            json!({ "change": "factory-removed", "name": "gmq" }),
        ),
        (
            outside,
            json!({ "change": "outside-changed", "worktrees": [] }),
        ),
    ] {
        assert_eq!(serde_json::to_value(&change).expect("written"), json);
        assert_eq!(
            serde_json::from_value::<TreeChange>(json).expect("read"),
            change
        );
    }
}

#[test]
fn the_changes_to_a_later_tree_make_it() {
    let earlier = Tree {
        factories: vec![
            factory("gmq", FactoryStatus::Ready, Contents::default()),
            factory("kp", FactoryStatus::Reading, Contents::default()),
            factory("robin", FactoryStatus::Ready, Contents::default()),
        ],
        outside: vec![],
    };
    let later = Tree {
        factories: vec![
            factory("beta", FactoryStatus::Ready, Contents::default()),
            factory("kp", FactoryStatus::Ready, Contents::default()),
            factory("robin", FactoryStatus::Ready, Contents::default()),
        ],
        outside: vec![worktree("/git/notes", WorktreeKind::Clone, "main")],
    };

    let changes = earlier.changes_to(&later);
    let mut changed = earlier.clone();
    for change in changes.clone() {
        changed.apply(change);
    }

    assert_eq!(changes.len(), 4);
    assert_eq!(changed, later);
    assert_eq!(later.changes_to(&later), []);
}

#[test]
fn the_operations_are_read_by_their_name() {
    let start: WorkspacesOperation = serde_json::from_value(json!({
        "operation": "start-workspace",
        "factory": "kp",
        "prompt": "Fix authz",
    }))
    .expect("read");
    let remove: WorkspacesOperation = serde_json::from_value(json!({
        "operation": "remove-workspace",
        "workspace": "kp/0.19/authz",
        "consent": { "forget": ["/git/kp/0.19/authz/docs"], "lose_work": ["/git/kp/0.19/authz/platform"] },
    }))
    .expect("read");
    let archive: WorkspacesOperation = serde_json::from_value(json!({
        "operation": "archive-workspace",
        "workspace": "kp/0.19/authz",
    }))
    .expect("read");
    let adopt = AdoptWorktree {
        path: "/git/kp/0.19/api_v2".into(),
        name: Some("api".parse().expect("a name")),
    };

    assert_eq!(
        start,
        WorkspacesOperation::StartWorkspace(StartWorkspace {
            factory: "kp".parse().expect("a factory name"),
            folders: vec![],
            prompt: "Fix authz".into(),
            name: None,
            repositories: vec![],
            base: None,
            parent: None,
            placement: Placement::Anywhere,
            first_session: None,
        })
    );
    let both = Consent {
        forget: ["/git/kp/0.19/authz/docs".into()].into(),
        lose_work: ["/git/kp/0.19/authz/platform".into()].into(),
    };
    assert_eq!(
        remove,
        WorkspacesOperation::RemoveWorkspace(RemoveWorkspace {
            workspace: "kp/0.19/authz".parse().expect("an address"),
            consent: both.clone(),
        })
    );
    assert_eq!(
        serde_json::to_value(&both).expect("written"),
        json!({
            "forget": ["/git/kp/0.19/authz/docs"],
            "lose_work": ["/git/kp/0.19/authz/platform"],
        })
    );
    let lose_work = Consent {
        forget: [].into(),
        ..both
    };
    assert_eq!(
        serde_json::to_value(&lose_work).expect("written"),
        json!({ "lose_work": ["/git/kp/0.19/authz/platform"] })
    );
    let unforced = ArchiveWorkspace {
        workspace: "kp/0.19/authz".parse().expect("an address"),
        consent: Consent::default(),
    };
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&unforced)).expect("written"),
        json!({ "operation": "archive-workspace", "workspace": "kp/0.19/authz" })
    );
    assert_eq!(archive, WorkspacesOperation::ArchiveWorkspace(unforced));
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&adopt)).expect("written"),
        json!({ "operation": "adopt-worktree", "path": "/git/kp/0.19/api_v2", "name": "api" })
    );
    assert_eq!(
        WorkspacesOperation::NAMES,
        [
            "start-workspace",
            "adopt-worktree",
            "archive-workspace",
            "remove-workspace"
        ]
    );
}

#[test]
fn a_workspace_that_ended_says_where_nothing_was_found() {
    let whole = serde_json::to_value(authz()).expect("written");
    let seen = Ended {
        workspace: authz(),
        nothing_at: vec![],
        merged: vec![],
    };
    let unseen = Ended {
        nothing_at: vec!["/git/kp/0.19/authz".into()],
        ..seen.clone()
    };

    let mut with_path = whole.clone();
    with_path["nothing_at"] = json!(["/git/kp/0.19/authz"]);
    assert_eq!(serde_json::to_value(&seen).expect("written"), whole);
    assert_eq!(serde_json::to_value(&unseen).expect("written"), with_path);
    assert_eq!(
        serde_json::from_value::<Ended>(with_path).expect("read"),
        unseen
    );
}

#[test]
fn it_is_said_what_was_merged_and_why_that_is_not_known() {
    for (merged, json, text) in [
        (
            MergedAt::Merged { pull_request: 12 },
            json!({ "is": "merged", "pull_request": 12 }),
            "its own commits were merged as #12",
        ),
        (
            MergedAt::NotMerged {
                repository: "github.com/acme/platform".parse().expect("a repository"),
                branch: "feat/authz".parse().expect("a branch"),
            },
            json!({ "is": "not-merged", "repository": "github.com/acme/platform", "branch": "feat/authz" }),
            "no pull request of the branch `feat/authz` in `github.com/acme/platform` was merged at the commit that is \
             checked out",
        ),
        (
            MergedAt::NoForge,
            json!({ "is": "no-forge" }),
            "whether it was merged is not known: its repository is on no forge that komrade asks",
        ),
    ] {
        assert_eq!(serde_json::to_value(&merged).expect("written"), json);
        assert_eq!(
            serde_json::from_value::<MergedAt>(json).expect("read"),
            merged
        );
        assert_eq!(merged.to_string(), text);
    }
    let ended = Ended {
        workspace: authz(),
        nothing_at: vec![],
        merged: vec![MergedWorktree {
            path: "/git/kp/0.19/authz".into(),
            pull_request: 12,
        }],
    };
    assert_eq!(
        serde_json::to_value(ended).expect("written")["merged"],
        json!([{ "path": "/git/kp/0.19/authz", "pull_request": 12 }])
    );
}

#[test]
fn the_errors_say_their_case_and_what_would_be_lost() {
    let needed = EndWorkspaceError::ConsentNeeded {
        workspace: "kp/0.19/authz".parse().expect("an address"),
        to_give_up: Box::new(ToGiveUp {
            work: vec![WorkToLose {
                path: "/git/kp/0.19/authz/platform".into(),
                uncommitted: 2,
                unpushed: 0,
                only_tagged: 0,
                merged: Some(MergedAt::NotAnswered {
                    reason: "the forge cannot be reached".into(),
                }),
            }],
            nested: [
                ("a", 0, 1),
                ("b", 0, 0),
                ("c", 0, 0),
                ("d", 0, 0),
                ("e", 0, 0),
                ("tagged", 0, 0),
            ]
            .map(|(name, uncommitted, unpushed)| NestedRepository {
                path: format!("/git/kp/0.19/authz/platform/target/{name}").into(),
                work: NestedWork::Read {
                    uncommitted,
                    unpushed,
                    only_tagged: usize::from(name == "tagged"),
                },
            })
            .into_iter()
            .chain([NestedRepository {
                path: "/git/kp/0.19/authz/platform/target/f".into(),
                work: NestedWork::NotRead {
                    not_read: "no git repository".into(),
                },
            }])
            .collect(),
            not_read: vec![Unknown {
                path: "/git/kp/0.19/authz/web".into(),
                reason: "its clone is gone".into(),
            }],
            not_found: vec![Unknown {
                path: "/git/kp/0.19/authz/docs".into(),
                reason: "its disk may be missing".into(),
            }],
        }),
    };

    assert_eq!(
        needed.to_string(),
        "the workspace `kp/0.19/authz` did not end. Agree to lose this work: `/git/kp/0.19/authz/platform` has 2 files \
         not committed and 0 commits on no remote (whether it was merged could not be asked: the forge cannot be reached). \
         Agree to lose these nested git repositories: \
         `/git/kp/0.19/authz/platform/target/a` has 0 files not committed and 1 commits on no remote; \
         `/git/kp/0.19/authz/platform/target/tagged` has 0 files not committed and 0 commits on no remote, and 1 commits \
         that only a tag holds, which may be on no remote; \
         `/git/kp/0.19/authz/platform/target/f` could not be read (no git repository); nothing would be lost with \
         `/git/kp/0.19/authz/platform/target/b`, `/git/kp/0.19/authz/platform/target/c`, \
         `/git/kp/0.19/authz/platform/target/d` and 1 more. Agree to lose what could not be read at `/git/kp/0.19/authz/web` \
         (its clone is gone). Agree to forget what was not found at `/git/kp/0.19/authz/docs` (its disk may be missing)"
    );
    assert_eq!(
        serde_json::to_value(&needed).expect("written"),
        json!({
            "error": "consent-needed",
            "workspace": "kp/0.19/authz",
            "work": [{
                "path": "/git/kp/0.19/authz/platform",
                "uncommitted": 2,
                "unpushed": 0,
                "only_tagged": 0,
                "merged": { "is": "not-answered", "reason": "the forge cannot be reached" },
            }],
            "nested": [
                { "path": "/git/kp/0.19/authz/platform/target/a", "uncommitted": 0, "unpushed": 1, "only_tagged": 0 },
                { "path": "/git/kp/0.19/authz/platform/target/b", "uncommitted": 0, "unpushed": 0, "only_tagged": 0 },
                { "path": "/git/kp/0.19/authz/platform/target/c", "uncommitted": 0, "unpushed": 0, "only_tagged": 0 },
                { "path": "/git/kp/0.19/authz/platform/target/d", "uncommitted": 0, "unpushed": 0, "only_tagged": 0 },
                { "path": "/git/kp/0.19/authz/platform/target/e", "uncommitted": 0, "unpushed": 0, "only_tagged": 0 },
                { "path": "/git/kp/0.19/authz/platform/target/tagged", "uncommitted": 0, "unpushed": 0, "only_tagged": 1 },
                { "path": "/git/kp/0.19/authz/platform/target/f", "not_read": "no git repository" },
            ],
            "not_read": [{ "path": "/git/kp/0.19/authz/web", "reason": "its clone is gone" }],
            "not_found": [{ "path": "/git/kp/0.19/authz/docs", "reason": "its disk may be missing" }],
        })
    );
    let written = serde_json::to_value(&needed).expect("written");
    let read: EndWorkspaceError = serde_json::from_value(written).expect("read");
    assert_eq!(read, needed);
    let of_one = json!({
        "error": "consent-needed",
        "workspace": "kp/0.19/authz",
        "not_found": [{ "path": "/git/kp/0.19/authz/docs", "reason": "its disk may be missing" }],
    });
    let read: EndWorkspaceError = serde_json::from_value(of_one.clone()).expect("read");
    assert_eq!(serde_json::to_value(&read).expect("written"), of_one);
    assert_eq!(
        serde_json::to_value(EndWorkspaceError::FoundAgain {
            workspace: "kp/0.19/authz".parse().expect("an address"),
            path: "/git/kp/0.19/authz".into(),
        })
        .expect("written"),
        json!({
            "error": "found-again",
            "workspace": "kp/0.19/authz",
            "path": "/git/kp/0.19/authz",
        })
    );
    assert_eq!(
        serde_json::to_value(StartWorkspaceError::NotFinished {
            workspace: "kp/0.19/authz".parse().expect("an address"),
            reason: "there is no branch `main`".into(),
        })
        .expect("written"),
        json!({
            "error": "not-finished",
            "workspace": "kp/0.19/authz",
            "reason": "there is no branch `main`",
        })
    );
    assert_eq!(
        serde_json::to_value(AdoptWorktreeError::NoName {
            path: "/git/kp/104-control".into(),
        })
        .expect("written"),
        json!({ "error": "no-name", "path": "/git/kp/104-control" })
    );
    assert_eq!(
        serde_json::to_value(AdoptWorktreeError::NotRead {
            path: "/git/kp/0.19".into(),
            reason: "Permission denied".into(),
        })
        .expect("written"),
        json!({ "error": "not-read", "path": "/git/kp/0.19", "reason": "Permission denied" })
    );
    assert_eq!(
        serde_json::to_value(AdoptWorktreeError::SessionsNotKept {
            workspace: "kp/0.19/authz".parse().expect("an address"),
            reason: "the disk is full".into(),
        })
        .expect("written"),
        json!({
            "error": "sessions-not-kept",
            "workspace": "kp/0.19/authz",
            "reason": "the disk is full",
        })
    );
}
