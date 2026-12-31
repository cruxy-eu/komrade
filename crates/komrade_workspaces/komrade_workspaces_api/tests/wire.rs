//! The JSON of workspaces on the control plane, fixed.

use komrade_control_api::{AnyOperation, OperationRequest, Revision};
use komrade_kernel::{Repository, WorkspaceAddress};
use komrade_workspaces_api::{
    AddRepository, AddRepositoryError, AdoptWorktree, AdoptWorktreeError, ArchiveWorkspace,
    AskForge, BranchesToStartFrom, BuildDirectoriesIn, BuildDirectory, BuildSize, BuildSizeChange,
    BuildSizes, Caller, ChangeLayoutError, CleanBuildDirectories, Cleaned, CloseTab, Consent,
    Contents, Direction, Discovered, EndWorkspaceError, Ended, EveryWorkspace, FileList,
    FileListChange, FilesIn, FilesLeft, Folder, ForgetWorkspace, ForgetWorkspaceError,
    InConfiguredProject, LaidOut, LayoutChange, LayoutList, LeftBehind, Lobby, MergedAt,
    MergedWorktree, NestedRepository, NestedWork, OutsideWorktree, Pane, PaneId, PaneTab, PaneTree,
    PlaceTab, Placement, ProjectStatus, ProjectTree, Proposals, ProposeWorkspace, RemoveClone,
    RemoveWorkspace, RemoveWorktree, RemoveWorktreeError, Removed, RenameWorkspace,
    RenameWorkspaceError, SessionThere, ShareSplit, Split, SplitId, StartOn, StartWorkspace,
    StartWorkspaceError, TabPlace, ToGiveUp, Tree, TreeChange, TreeSearch, Unfinished,
    UnfinishedEnd, UnfinishedWork, Unknown, UnreadableWorkspace, Way, WorkToLose, Workspace,
    WorkspaceLayout, WorkspaceRepository, WorkspacesOperation, Worktree, WorktreeKind,
};
use serde_json::json;

fn project(name: &str, status: ProjectStatus, contents: Contents) -> ProjectTree {
    ProjectTree {
        name: name.parse().expect("a project name"),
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
        repositories: vec![WorkspaceRepository {
            repository: "github.com/cymo-eu/kp".parse().expect("a repository"),
            branches: vec!["authz".parse().expect("a branch")],
            base: Some("main".parse().expect("a branch")),
        }],
        can_join: vec![],
        worktrees: vec![worktree(
            "/git/kp/0.19/authz",
            WorktreeKind::Linked,
            "authz",
        )],
        placed_at: Some("2026-12-20T09:00:00Z".parse().expect("a moment")),
        archived_at: None,
        unfinished: None,
    }
}

/// A clone at `path`, on `main`, in no project.
fn outside(path: &str, configured_project: Option<InConfiguredProject>) -> OutsideWorktree {
    OutsideWorktree {
        worktree: worktree(path, WorktreeKind::Clone, "main"),
        configured_project,
    }
}

#[test]
fn the_tree_is_its_projects_with_their_folders_and_what_is_outside() {
    let hq = InConfiguredProject {
        name: "cruxy/hq".into(),
        aliases: vec!["cx/hq".into()],
        directory: "/git/cruxy/hq".into(),
    };
    let tree = Tree {
        projects: vec![
            project(
                "gmq",
                ProjectStatus::Unavailable {
                    reason: "the disk is full".into(),
                },
                Contents::default(),
            ),
            project(
                "kp",
                ProjectStatus::Ready,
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
                    ..Contents::default()
                },
            ),
        ],
        outside: vec![
            outside("/git/cruxy/hq/main", Some(hq)),
            OutsideWorktree {
                worktree: Worktree {
                    path: "/git/notes".into(),
                    kind: WorktreeKind::Clone,
                    repository: None,
                    branch: None,
                },
                configured_project: None,
            },
        ],
        search: TreeSearch::Done,
    };

    let written = serde_json::to_value(&tree).expect("written");

    assert_eq!(
        written,
        json!({
            "projects": [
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
                            "placed_at": "2026-12-20T09:00:00Z",
                            "title": "Fix authz",
                            "prompt": "Fix authz",
                            "placement": "anywhere",
                            "machine": "laptop",
                            "directory": "/git/kp/0.19/authz",
                            "parent": "kp/main",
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
            "outside": [
                {
                    "path": "/git/cruxy/hq/main",
                    "kind": "clone",
                    "repository": "github.com/cymo-eu/kp",
                    "branch": "main",
                    "configured_project": {
                        "name": "cruxy/hq",
                        "aliases": ["cx/hq"],
                        "directory": "/git/cruxy/hq",
                    },
                },
                { "path": "/git/notes", "kind": "clone" },
            ],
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
            "placed_at": "2026-12-20T09:00:00Z",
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
fn a_workspace_says_which_repositories_can_join_it_and_which_one_does() {
    let docs: Repository = "github.com/cymo-eu/docs".parse().expect("a repository");
    let nothing_can = serde_json::to_value(authz()).expect("written");
    let can_join = Workspace {
        can_join: vec![docs],
        ..authz()
    };

    let written = serde_json::to_value(&can_join).expect("written");

    assert!(nothing_can.get("can_join").is_none(), "{nothing_can}");
    assert_eq!(written["can_join"], json!(["github.com/cymo-eu/docs"]));
    assert_eq!(
        serde_json::from_value::<Workspace>(written).expect("read"),
        can_join
    );
}

#[test]
fn a_repository_is_added_by_name_and_a_refusal_says_its_case() {
    let docs: Repository = "github.com/cymo-eu/docs".parse().expect("a repository");
    let workspace: WorkspaceAddress = "kp/0.19/authz".parse().expect("an address");
    let add = AddRepository {
        workspace: workspace.clone(),
        repository: docs.clone(),
    };
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&add)).expect("written"),
        json!({
            "operation": "add-repository",
            "workspace": "kp/0.19/authz",
            "repository": "github.com/cymo-eu/docs",
        })
    );

    let path = "/git/kp/0.19/authz/docs".into();
    for (error, json, says) in [
        (
            AddRepositoryError::IsWorktree {
                workspace: workspace.clone(),
            },
            json!({ "error": "is-worktree", "workspace": "kp/0.19/authz" }),
            "the directory of the workspace `kp/0.19/authz` is a worktree itself, so another has no place there: \
             archive it, and start a workspace from its branch",
        ),
        (
            AddRepositoryError::HasRepository {
                workspace: workspace.clone(),
                repository: Box::new(docs),
            },
            json!({
                "error": "has-repository",
                "workspace": "kp/0.19/authz",
                "repository": "github.com/cymo-eu/docs",
            }),
            "the workspace `kp/0.19/authz` has `github.com/cymo-eu/docs` already",
        ),
        (
            AddRepositoryError::CheckedOutAt {
                branch: "authz".parse().expect("a branch"),
                path: "/git/kp/docs".into(),
            },
            json!({ "error": "checked-out-at", "branch": "authz", "path": "/git/kp/docs" }),
            "the branch `authz` is checked out at `/git/kp/docs`",
        ),
        (
            AddRepositoryError::PathTaken { path },
            json!({ "error": "path-taken", "path": "/git/kp/0.19/authz/docs" }),
            "there is something at `/git/kp/0.19/authz/docs` already, where the worktree goes",
        ),
        (
            AddRepositoryError::NotFinished {
                workspace,
                reason: "the disk is full".into(),
            },
            json!({
                "error": "not-finished",
                "workspace": "kp/0.19/authz",
                "reason": "the disk is full",
            }),
            "the workspace `kp/0.19/authz` has the repository, and that is not finished: the disk is full",
        ),
    ] {
        assert_eq!(error.to_string(), says);
        assert_eq!(serde_json::to_value(&error).expect("written"), json);
        let read: AddRepositoryError = serde_json::from_value(json).expect("read");
        assert_eq!(read, error);
    }
}

#[test]
fn a_change_of_the_tree_says_which_part_it_is_about() {
    let changed = TreeChange::ProjectChanged {
        project: project("kp", ProjectStatus::Reading, Contents::default()),
    };
    let removed = TreeChange::ProjectRemoved {
        name: "gmq".parse().expect("a project name"),
    };
    let outside = TreeChange::OutsideChanged { worktrees: vec![] };

    for (change, json) in [
        (
            changed,
            json!({
                "change": "project-changed",
                "project": {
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
            json!({ "change": "project-removed", "name": "gmq" }),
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
        projects: vec![
            project("gmq", ProjectStatus::Ready, Contents::default()),
            project("kp", ProjectStatus::Reading, Contents::default()),
            project("robin", ProjectStatus::Ready, Contents::default()),
        ],
        outside: vec![],
        search: TreeSearch::First,
    };
    let later = Tree {
        projects: vec![
            project("beta", ProjectStatus::Ready, Contents::default()),
            project("kp", ProjectStatus::Ready, Contents::default()),
            project("robin", ProjectStatus::Ready, Contents::default()),
        ],
        outside: vec![outside("/git/notes", None)],
        search: TreeSearch::Done,
    };

    let changes = earlier.changes_to(&later);
    let mut changed = earlier.clone();
    for change in changes.clone() {
        changed.apply(change);
    }

    assert_eq!(changes.len(), 5);
    let done = TreeChange::SearchChanged {
        search: TreeSearch::Done,
    };
    assert_eq!(changes.last(), Some(&done), "after everything found");
    let written = json!({ "change": "search-changed", "search": "done" });
    assert_eq!(serde_json::to_value(&done).expect("written"), written);
    assert_eq!(changed, later);
    assert_eq!(later.changes_to(&later), []);
}

#[test]
fn the_operations_are_read_by_their_name() {
    let start: WorkspacesOperation = serde_json::from_value(json!({
        "operation": "start-workspace",
        "project": "kp",
        "prompt": "Fix authz",
    }))
    .expect("read");
    let remove: WorkspacesOperation = serde_json::from_value(json!({
        "operation": "remove-workspace",
        "workspace": "kp/0.19/authz",
        "consent": { "forget": ["/git/kp/0.19/authz/docs"], "lose_work": ["/git/kp/0.19/authz/platform"],
            "end_sessions": ["a1b2c3d4"] },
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
            project: "kp".parse().expect("a project name"),
            folders: vec![],
            prompt: "Fix authz".into(),
            name: None,
            branch: None,
            repositories: vec![],
            base: None,
            parent: None,
            placement: Placement::Anywhere,
        })
    );
    let both = Consent {
        forget: ["/git/kp/0.19/authz/docs".into()].into(),
        lose_work: ["/git/kp/0.19/authz/platform".into()].into(),
        end_sessions: ["a1b2c3d4".into()].into(),
    };
    assert_eq!(
        remove,
        WorkspacesOperation::RemoveWorkspace(RemoveWorkspace {
            workspace: "kp/0.19/authz".parse().expect("an address"),
            consent: both.clone(),
            caller: None,
        })
    );
    assert_eq!(
        serde_json::to_value(&both).expect("written"),
        json!({
            "forget": ["/git/kp/0.19/authz/docs"],
            "lose_work": ["/git/kp/0.19/authz/platform"],
            "end_sessions": ["a1b2c3d4"],
        })
    );
    let lose_work = Consent {
        forget: [].into(),
        end_sessions: [].into(),
        ..both
    };
    assert_eq!(
        serde_json::to_value(&lose_work).expect("written"),
        json!({ "lose_work": ["/git/kp/0.19/authz/platform"] })
    );
    let unforced = ArchiveWorkspace {
        workspace: "kp/0.19/authz".parse().expect("an address"),
        consent: Consent::default(),
        caller: None,
    };
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&unforced)).expect("written"),
        json!({ "operation": "archive-workspace", "workspace": "kp/0.19/authz" })
    );
    let from_inside = json!({
        "workspace": "kp/0.19/authz",
        "caller": {
            "terminal": "kp/0.19/authz/claude",
            "lobby": { "command": "komrade session pick", "directory": "/home/me" },
        },
    });
    let read: ArchiveWorkspace = serde_json::from_value(from_inside.clone()).expect("read");
    assert_eq!(serde_json::to_value(&read).expect("written"), from_inside);
    assert_eq!(archive, WorkspacesOperation::ArchiveWorkspace(unforced));
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&adopt)).expect("written"),
        json!({ "operation": "adopt-worktree", "path": "/git/kp/0.19/api_v2", "name": "api" })
    );
    assert_eq!(
        WorkspacesOperation::NAMES,
        [
            "start-workspace",
            "propose-workspace",
            "list-branches",
            "add-repository",
            "adopt-worktree",
            "rename-workspace",
            "archive-workspace",
            "remove-workspace",
            "forget-workspace",
            "remove-worktree",
            "remove-clone",
            "clean-build-directories",
            "place-tab",
            "close-tab",
            "share-split",
        ]
    );
}

#[test]
fn a_workspace_that_ended_says_where_nothing_was_found() {
    let whole = serde_json::to_value(authz()).expect("written");
    let seen = Ended {
        workspace: authz(),
        nothing_at: vec![],
        files_at: vec![],
        merged: vec![],
        left: None,
    };
    let unseen = Ended {
        nothing_at: vec!["/git/kp/0.19/authz".into()],
        files_at: vec!["/git/kp/0.19/tools".into()],
        ..seen.clone()
    };

    let mut with_path = whole.clone();
    with_path["nothing_at"] = json!(["/git/kp/0.19/authz"]);
    with_path["files_at"] = json!(["/git/kp/0.19/tools"]);
    assert_eq!(serde_json::to_value(&seen).expect("written"), whole);
    assert_eq!(serde_json::to_value(&unseen).expect("written"), with_path);
    assert_eq!(
        serde_json::from_value::<Ended>(with_path).expect("read"),
        unseen
    );
}

#[test]
fn a_workspace_that_ended_says_which_directory_stays_and_why() {
    let ended = Ended {
        workspace: authz(),
        nothing_at: vec![],
        files_at: vec![],
        merged: vec![],
        left: Some(LeftBehind {
            path: "/git/kp/0.19/authz".into(),
            reason: "it holds `notes`".into(),
        }),
    };
    let mut json = serde_json::to_value(authz()).expect("written");
    json["left"] = json!({ "path": "/git/kp/0.19/authz", "reason": "it holds `notes`" });
    assert_eq!(serde_json::to_value(&ended).expect("written"), json);
    assert_eq!(serde_json::from_value::<Ended>(json).expect("read"), ended);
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
        files_at: vec![],
        merged: vec![MergedWorktree {
            path: "/git/kp/0.19/authz".into(),
            pull_request: 12,
        }],
        left: None,
    };
    assert_eq!(
        serde_json::to_value(ended).expect("written")["merged"],
        json!([{ "path": "/git/kp/0.19/authz", "pull_request": 12 }])
    );
}

#[test]
fn the_sessions_with_an_agent_that_works_come_with_what_would_be_lost() {
    let there = |id: &str| SessionThere {
        id: id.into(),
        terminal: format!("kp/authz/{id}"),
    };
    let needed = EndWorkspaceError::ConsentNeeded {
        workspace: "kp/authz".parse().expect("an address"),
        to_give_up: Box::new(ToGiveUp {
            working: vec![there("claude"), there("docs")],
            may_work: vec![there("tests")],
            ..ToGiveUp::default()
        }),
        unfinished: None,
    };

    let written = serde_json::to_value(&needed).expect("written");

    assert_eq!(
        written,
        json!({
            "error": "consent-needed",
            "workspace": "kp/authz",
            "working": [
                { "id": "claude", "terminal": "kp/authz/claude" },
                { "id": "docs", "terminal": "kp/authz/docs" },
            ],
            "may_work": [{ "id": "tests", "terminal": "kp/authz/tests" }],
        })
    );
    let read: EndWorkspaceError = serde_json::from_value(written).expect("read");
    assert_eq!(read, needed);
    assert_eq!(
        needed.to_string(),
        "the workspace `kp/authz` did not end. Agree to cut off the agents that work in kp/authz/claude, \
         kp/authz/docs. An agent may be working in kp/authz/tests too"
    );
}

#[test]
fn an_end_that_is_not_finished_is_said_with_what_holds_it_back() {
    let written = json!({
        "error": "consent-needed",
        "workspace": "kp/authz",
        "working": [{ "id": "claude", "terminal": "kp/authz/claude" }],
        "unfinished": "archiving",
    });

    let read: EndWorkspaceError = serde_json::from_value(written.clone()).expect("read");

    assert!(
        matches!(
            read,
            EndWorkspaceError::ConsentNeeded {
                unfinished: Some(UnfinishedEnd::Archiving),
                ..
            }
        ),
        "{read:?}"
    );
    assert_eq!(serde_json::to_value(&read).expect("written"), written);
    assert_eq!(
        read.to_string(),
        "the workspace `kp/authz` did not end. Agree to cut off the agents that work in kp/authz/claude. It began to \
         be archived before, and the daemon goes on with that by itself, at the latest at its next start, \
         unless work would be lost or an agent works"
    );
}

#[test]
fn the_errors_say_their_case_and_what_would_be_lost() {
    let needed = EndWorkspaceError::ConsentNeeded {
        workspace: "kp/0.19/authz".parse().expect("an address"),
        unfinished: None,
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
            .chain([NestedRepository {
                path: "/git/kp/0.19/authz/platform/inner".into(),
                work: NestedWork::Folder {
                    folder_of: "kp/inner".parse().expect("an address"),
                },
            }])
            .collect(),
            worktrees: vec!["/git/kp/lib-fix".into()],
            not_read: vec![Unknown {
                path: "/git/kp/0.19/authz/web".into(),
                reason: "its clone is gone".into(),
            }],
            not_found: vec![Unknown {
                path: "/git/kp/0.19/authz/docs".into(),
                reason: "its disk may be missing".into(),
            }],
            without_git: vec!["/git/kp/0.19/authz/tools".into()],
            ..ToGiveUp::default()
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
         `/git/kp/0.19/authz/platform/target/d` and 1 more. Agree to lose the files in these folders, which are no \
         git repositories: `/git/kp/0.19/authz/platform/inner` of the workspace `kp/inner`. Agree to leave these worktrees without their clone: \
         `/git/kp/lib-fix`. Agree to lose what could not be read at `/git/kp/0.19/authz/web` \
         (its clone is gone). Agree to forget what was not found at `/git/kp/0.19/authz/docs` (its disk may be missing). \
         Agree to forget these worktrees, whose `.git` is gone and whose files stay: `/git/kp/0.19/authz/tools`"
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
                { "path": "/git/kp/0.19/authz/platform/inner", "folder_of": "kp/inner" },
            ],
            "worktrees": ["/git/kp/lib-fix"],
            "not_read": [{ "path": "/git/kp/0.19/authz/web", "reason": "its clone is gone" }],
            "not_found": [{ "path": "/git/kp/0.19/authz/docs", "reason": "its disk may be missing" }],
            "without_git": ["/git/kp/0.19/authz/tools"],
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
        serde_json::to_value(StartWorkspaceError::NoOrigin {
            project: "kp".parse().expect("a project"),
            clones: vec!["/git/kp/notes".into()],
            reason: "no `origin` names the one of `/git/kp/notes`".into(),
        })
        .expect("written"),
        json!({
            "error": "no-origin",
            "project": "kp",
            "clones": ["/git/kp/notes"],
            "reason": "no `origin` names the one of `/git/kp/notes`",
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
            path: "/git/kp/___".into(),
        })
        .expect("written"),
        json!({ "error": "no-name", "path": "/git/kp/___" })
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

#[test]
fn removing_what_is_no_workspace_says_whether_a_whole_clone_goes_and_what_is_agreed_to() {
    let operations = [
        (
            WorkspacesOperation::RemoveWorktree(RemoveWorktree {
                path: "/git/kp/0.19/authz".into(),
                lose_work: ["/git/kp/0.19/authz".into()].into(),
                end_sessions: ["a1b2c3d4".into()].into(),
            }),
            json!({
                "operation": "remove-worktree",
                "path": "/git/kp/0.19/authz",
                "lose_work": ["/git/kp/0.19/authz"],
                "end_sessions": ["a1b2c3d4"],
            }),
        ),
        (
            WorkspacesOperation::RemoveClone(RemoveClone {
                path: "/git/kp/main".into(),
                lose_work: [].into(),
                end_sessions: [].into(),
            }),
            json!({ "operation": "remove-clone", "path": "/git/kp/main" }),
        ),
        (
            WorkspacesOperation::RenameWorkspace(RenameWorkspace {
                workspace: "kp/main".parse().expect("an address"),
                title: "The platform".into(),
            }),
            json!({ "operation": "rename-workspace", "workspace": "kp/main", "title": "The platform" }),
        ),
        (
            WorkspacesOperation::ForgetWorkspace(ForgetWorkspace {
                workspace: "kp/main".parse().expect("an address"),
            }),
            json!({ "operation": "forget-workspace", "workspace": "kp/main" }),
        ),
        (
            WorkspacesOperation::CleanBuildDirectories(CleanBuildDirectories {
                path: "/git/kp/main".into(),
            }),
            json!({ "operation": "clean-build-directories", "path": "/git/kp/main" }),
        ),
    ];
    for (operation, expected) in operations {
        assert_eq!(serde_json::to_value(&operation).expect("written"), expected);
        let read: WorkspacesOperation = serde_json::from_value(expected).expect("read");
        assert_eq!(read, operation);
    }
}

#[test]
fn removing_a_workspace_says_where_i_am_and_is_answered_with_what_was_not_removed() {
    let remove = RemoveWorkspace {
        workspace: "kp/authz".parse().expect("an address"),
        consent: Consent::default(),
        caller: Some(Caller {
            terminal: "kp/authz/claude".into(),
            lobby: Lobby {
                command: "komrade session pick".into(),
                directory: "/home/me".into(),
            },
        }),
    };
    let asked = json!({
        "operation": "remove-workspace",
        "workspace": "kp/authz",
        "caller": {
            "terminal": "kp/authz/claude",
            "lobby": { "command": "komrade session pick", "directory": "/home/me" },
        },
    });
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&remove)).expect("written"),
        asked
    );
    let read: WorkspacesOperation = serde_json::from_value(asked).expect("read");
    assert_eq!(read, WorkspacesOperation::RemoveWorkspace(remove));

    let left = EndWorkspaceError::NotEnded {
        workspace: "kp/authz".parse().expect("an address"),
        reason: "it is locked".into(),
        worktrees: vec!["/git/kp/authz/docs".into(), "/git/kp/authz/web".into()],
    };
    assert_eq!(
        serde_json::to_value(&left).expect("written"),
        json!({
            "error": "not-ended",
            "workspace": "kp/authz",
            "reason": "it is locked",
            "worktrees": ["/git/kp/authz/docs", "/git/kp/authz/web"],
        })
    );
    assert_eq!(
        left.to_string(),
        "the workspace `kp/authz` did not end: it is locked. Its sessions ended, and these worktrees were not removed: \
         `/git/kp/authz/docs`, `/git/kp/authz/web`"
    );
    let before =
        json!({ "error": "not-ended", "workspace": "kp/authz", "reason": "tmux did not answer" });
    let read: EndWorkspaceError = serde_json::from_value(before.clone()).expect("read");
    assert_eq!(serde_json::to_value(read).expect("written"), before);
}

#[test]
fn what_removing_a_worktree_or_a_clone_is_answered_with() {
    let path = || "/git/kp/main".into();
    let refused = RemoveWorktreeError::ConsentNeeded {
        path: path(),
        to_give_up: Box::new(ToGiveUp {
            work: vec![WorkToLose {
                path: path(),
                uncommitted: 1,
                unpushed: 0,
                only_tagged: 0,
                merged: None,
            }],
            worktrees: vec!["/git/kp/authz".into()],
            ..ToGiveUp::default()
        }),
    };
    let expected = json!({
        "error": "consent-needed",
        "path": "/git/kp/main",
        "work": [{ "path": "/git/kp/main", "uncommitted": 1, "unpushed": 0, "only_tagged": 0 }],
        "worktrees": ["/git/kp/authz"],
    });
    assert_eq!(serde_json::to_value(&refused).expect("written"), expected);
    let read: RemoveWorktreeError = serde_json::from_value(expected).expect("read");
    assert_eq!(read, refused);
    assert_eq!(
        refused.to_string(),
        "`/git/kp/main` was not removed. Agree to lose this work: `/git/kp/main` has 1 files not committed and \
         0 commits on no remote. Agree to leave these worktrees without their clone: `/git/kp/authz`"
    );
    for (error, expected) in [
        (
            RemoveWorktreeError::IsClone { path: path() },
            json!({ "error": "is-clone", "path": "/git/kp/main" }),
        ),
        (
            RemoveWorktreeError::HoldsSessions {
                path: path(),
                sessions: vec![SessionThere {
                    id: "a1b2c3d4".into(),
                    terminal: "claude".into(),
                }],
            },
            json!({
                "error": "holds-sessions",
                "path": "/git/kp/main",
                "sessions": [{ "id": "a1b2c3d4", "terminal": "claude" }],
            }),
        ),
    ] {
        assert_eq!(serde_json::to_value(error).expect("written"), expected);
    }
    let half_removed = RemoveWorktreeError::NotRemoved {
        path: path(),
        reason: "Permission denied".into(),
        ended: vec![SessionThere {
            id: "a1b2c3d4".into(),
            terminal: "claude".into(),
        }],
        files: FilesLeft::MaybeNotAll,
    };
    assert_eq!(
        serde_json::to_value(&half_removed).expect("written"),
        json!({
            "error": "not-removed",
            "path": "/git/kp/main",
            "reason": "Permission denied",
            "ended": [{ "id": "a1b2c3d4", "terminal": "claude" }],
            "files": "maybe-not-all",
        })
    );
    assert_eq!(
        half_removed.to_string(),
        "`/git/kp/main` was not removed: Permission denied. These sessions had ended by then: claude. Some of its \
         files may be gone: ask again to go on"
    );
    let untouched = json!({ "error": "not-removed", "path": "/git/kp/main", "reason": "locked" });
    let read: RemoveWorktreeError = serde_json::from_value(untouched.clone()).expect("read");
    assert_eq!(serde_json::to_value(read).expect("written"), untouched);
    let merged = Removed {
        path: path(),
        pull_request: Some(12),
        left: None,
    };
    assert_eq!(
        serde_json::to_value(merged).expect("written"),
        json!({ "path": "/git/kp/main", "pull_request": 12 })
    );
    let with_a_rest = Removed {
        path: path(),
        pull_request: None,
        left: Some(LeftBehind {
            path: "/git/kp/.main.cloning-x1Yz".into(),
            reason: "Permission denied".into(),
        }),
    };
    assert_eq!(
        serde_json::to_value(with_a_rest).expect("written"),
        json!({
            "path": "/git/kp/main",
            "left": { "path": "/git/kp/.main.cloning-x1Yz", "reason": "Permission denied" },
        })
    );
    for (kept, expected) in [
        (vec![], json!({ "path": "/git/kp/main", "bytes": 4096 })),
        (
            vec!["/git/kp/main/target".into()],
            json!({ "path": "/git/kp/main", "bytes": 4096, "kept": ["/git/kp/main/target"] }),
        ),
    ] {
        let cleaned = Cleaned {
            path: path(),
            bytes: 4096,
            kept,
        };
        assert_eq!(serde_json::to_value(cleaned).expect("written"), expected);
    }
    let readable = ForgetWorkspaceError::Readable {
        workspace: "kp/main".parse().expect("an address"),
    };
    assert_eq!(
        serde_json::to_value(readable).expect("written"),
        json!({ "error": "readable", "workspace": "kp/main" })
    );
    let too_long = RenameWorkspaceError::TitleTooLong {
        length: 61,
        longest: 60,
    };
    assert_eq!(
        serde_json::to_value(too_long).expect("written"),
        json!({ "error": "title-too-long", "length": 61, "longest": 60 })
    );
    let control = RenameWorkspaceError::ControlCharacter {
        title: "a\u{7}".into(),
    };
    assert_eq!(
        serde_json::to_value(control).expect("written"),
        json!({ "error": "control-character", "title": "a\u{7}" })
    );
}

#[test]
fn a_workspace_that_cannot_be_read_is_listed_with_its_reason() {
    let contents = Contents {
        unreadable: vec![UnreadableWorkspace {
            address: "kp/main".parse().expect("an address"),
            directory: Some("/git/kp/main".into()),
            reason: "expected value at line 1".into(),
        }],
        ..Contents::default()
    };
    let expected = json!({
        "workspaces": [],
        "discovered": [],
        "unreadable": [{
            "address": "kp/main",
            "directory": "/git/kp/main",
            "reason": "expected value at line 1",
        }],
        "folders": [],
    });
    assert_eq!(serde_json::to_value(&contents).expect("written"), expected);

    let from_an_older_daemon = json!({ "workspaces": [], "discovered": [], "folders": [] });
    let read: Contents = serde_json::from_value(from_an_older_daemon.clone()).expect("read");
    assert_eq!(read, Contents::default());
    assert_eq!(
        serde_json::to_value(&read).expect("written"),
        from_an_older_daemon
    );
}

#[test]
fn the_sizes_of_build_directories_are_kept_by_worktree() {
    let measured = |path: &str, bytes| {
        BuildSizeChange::Measured(BuildSize {
            path: path.into(),
            bytes,
            directories: vec![BuildDirectory {
                path: "api/target".into(),
                bytes,
            }],
        })
    };
    let of_kp = BuildDirectoriesIn {
        project: Some("kp".parse().expect("a project name")),
    };
    assert_eq!(
        serde_json::to_value(of_kp).expect("written"),
        json!({ "project": "kp" })
    );
    let of_none = BuildDirectoriesIn::default();
    assert_eq!(serde_json::to_value(&of_none).expect("written"), json!({}));
    assert_eq!(
        serde_json::from_value::<BuildDirectoriesIn>(json!({})).expect("read"),
        of_none
    );
    assert_eq!(
        serde_json::to_value(measured("/git/kp/main", 4096)).expect("written"),
        json!({
            "change": "measured",
            "path": "/git/kp/main",
            "bytes": 4096,
            "directories": [{ "path": "api/target", "bytes": 4096 }],
        })
    );
    let gone = BuildSizeChange::Gone {
        path: "/git/kp/main".into(),
    };
    assert_eq!(
        serde_json::to_value(&gone).expect("written"),
        json!({ "change": "gone", "path": "/git/kp/main" })
    );

    let mut sizes = BuildSizes::default();
    for change in [
        measured("/git/kp/main", 1),
        measured("/git/kp/authz", 2),
        measured("/git/kp/authz", 3),
        gone,
    ] {
        sizes.apply(change);
    }
    assert_eq!(
        serde_json::to_value(sizes).expect("written"),
        json!({ "worktrees": [{
            "path": "/git/kp/authz",
            "bytes": 3,
            "directories": [{ "path": "api/target", "bytes": 3 }],
        }] })
    );
}

#[test]
fn a_proposal_is_asked_for_and_answered_as_documented() {
    let propose: WorkspacesOperation = serde_json::from_value(json!({
        "operation": "propose-workspace",
        "project": "kp",
        "folders": ["0.19"],
        "input": "partition metrics",
    }))
    .expect("read");
    let WorkspacesOperation::ProposeWorkspace(propose) = propose else {
        panic!("another operation: {propose:?}");
    };
    assert_eq!(propose.input, "partition metrics");
    assert_eq!(
        (&propose.name, &propose.branch, &propose.base),
        (&None, &None, &None)
    );
    assert_eq!(propose.ask, AskForge::IfOn);
    let once = ProposeWorkspace {
        ask: AskForge::Once,
        ..propose.clone()
    };
    let written = |it: &ProposeWorkspace| serde_json::to_value(it).expect("written");
    assert_eq!(written(&once)["ask"], json!("once"));
    let known = ProposeWorkspace {
        ask: AskForge::Known,
        ..propose.clone()
    };
    assert_eq!(written(&known)["ask"], json!("known"));
    assert_eq!(written(&propose).get("ask"), None);

    let answer = json!({
        "proposals": [
            {
                "kind": "new",
                "workspace": "kp/0.19/partition-metrics",
                "branch": "partition-metrics",
                "repositories": ["github.com/acme/platform"],
                "starts_from": [{
                    "repository": "github.com/acme/platform",
                    "branch": "release/0.19",
                    "standing": "on-origin-alone",
                }],
            },
            {
                "kind": "checkout",
                "workspace": "kp/0.19/metrics",
                "branch": "fix/metrics",
                "repositories": ["github.com/acme/platform"],
                "stands": [{
                    "repository": "github.com/acme/platform",
                    "branch": "fix/metrics",
                    "standing": { "both": { "ahead": 0, "behind": 3 } },
                }],
            },
            { "kind": "open", "workspace": "kp/0.19/authz" },
            { "kind": "checked-out-at", "branch": "main", "path": "/git/kp/main" },
        ],
    });
    let read: Proposals = serde_json::from_value(answer.clone()).expect("read");
    assert_eq!(serde_json::to_value(read).expect("written"), answer);
}

#[test]
fn proposals_that_are_only_like_my_words_say_why_those_come_to_nothing() {
    let answer = json!({
        "proposals": [{ "kind": "open", "workspace": "kp/fix-inbox" }],
        "refused": { "error": "no-name" },
    });

    let read: Proposals = serde_json::from_value(answer.clone()).expect("read");

    assert_eq!(serde_json::to_value(read).expect("written"), answer);
}

#[test]
fn a_chosen_branch_is_new_or_there() {
    let new = StartOn::New("fix/inbox".parse().expect("a branch"));
    let existing = StartOn::Existing("fix/inbox".parse().expect("a branch"));

    assert_eq!(
        serde_json::to_value(new).expect("written"),
        json!({ "new": "fix/inbox" })
    );
    assert_eq!(
        serde_json::to_value(existing).expect("written"),
        json!({ "existing": "fix/inbox" })
    );
}

#[test]
fn the_branches_to_start_from_are_listed_by_repository() {
    let answer = json!({
        "repositories": [
            { "repository": "github.com/acme/platform", "branches": ["main", "release/0.19"] },
        ],
        "base": "release/0.19",
    });

    let read: BranchesToStartFrom = serde_json::from_value(answer.clone()).expect("read");

    assert_eq!(serde_json::to_value(read).expect("written"), answer);
    let reason = "git takes no branch name that has `..`: `a..b`".to_owned();
    assert_eq!(
        serde_json::to_value(StartWorkspaceError::NoBranchName { reason }).expect("written"),
        json!({
            "error": "no-branch-name",
            "reason": "git takes no branch name that has `..`: `a..b`",
        })
    );
}

#[test]
fn what_a_number_comes_to_is_a_proposal_of_its_pull_request_or_issue() {
    let answer = json!({ "proposals": [
        {
            "kind": "of-item",
            "item": {
                "repository": "github.com/acme/widgets",
                "number": 88,
                "title": "retry failed uploads",
                "author": "ada",
                "kind": "pull-request",
                "state": "draft",
                "branch": "fix/uploads",
                "base": "main",
                "as_of": "2027-01-15T08:00:00Z",
            },
            "makes": {
                "kind": "checkout",
                "workspace": "kp/retry-failed-uploads",
                "branch": "fix/uploads",
                "repositories": ["github.com/acme/widgets"],
                "stands": [{
                    "repository": "github.com/acme/widgets",
                    "branch": "fix/uploads",
                    "standing": "not-fetched",
                }],
            },
        },
        {
            "kind": "refused",
            "item": {
                "repository": "github.com/acme/gizmos",
                "number": 88,
                "title": "spin faster",
                "author": "ada",
                "kind": "pull-request",
                "state": "merged",
                "branch": "main",
                "base": "main",
                "from_fork": true,
            },
            "error": { "error": "from-fork", "number": 88 },
        },
        {
            "kind": "of-item",
            "item": {
                "repository": "github.com/acme/gadgets",
                "number": 88,
                "title": "gadgets stop",
                "author": "ada",
                "kind": "issue",
                "state": "open",
            },
            "makes": { "kind": "open", "workspace": "kp/gadgets-stop" },
        },
        {
            "kind": "none-found",
            "error": { "error": "forge-switched-off", "number": 88, "host": "github.com" },
        },
    ] });

    let read: Proposals = serde_json::from_value(answer.clone()).expect("read");

    assert_eq!(serde_json::to_value(read).expect("written"), answer);
}

#[test]
fn why_nothing_is_started_is_told_apart() {
    let refused = json!([
        { "error": "no-item", "number": 88, "repositories": ["github.com/acme/widgets"] },
        { "error": "not-looked-up", "number": 88, "reason": "offline" },
        { "error": "forge-switched-off", "number": 88, "host": "github.com" },
        { "error": "of-other-project", "repository": "github.com/acme/widgets", "project": "kp" },
        { "error": "of-no-project", "repository": "github.com/acme/widgets" },
        { "error": "has-its-branch", "number": 88, "branch": "fix/uploads" },
        { "error": "on-other-hub", "project": "gadgets", "hub": "studio" },
    ]);

    let read: Vec<StartWorkspaceError> = serde_json::from_value(refused.clone()).expect("read");

    assert_eq!(serde_json::to_value(read).expect("written"), refused);
}

#[test]
fn the_files_of_a_worktree_travel_whole_once_and_then_as_what_came_and_went() {
    let listed = |paths: &[&str], left_out| FileList::Listed {
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        left_out,
    };
    let name = FilesIn {
        path: "/git/kp/main".into(),
    };
    assert_eq!(
        serde_json::to_value(name).expect("written"),
        json!({ "path": "/git/kp/main" })
    );
    assert_eq!(
        serde_json::to_value(FileList::Reading).expect("written"),
        json!({ "files": "reading" })
    );
    let unavailable = FileList::Unavailable {
        reason: "no worktree is there".into(),
    };
    let first = listed(&["Cargo.toml", "src/lib.rs"], 0);
    let second = listed(&["Cargo.toml", "src/api.rs"], 3);
    let steps = [
        (
            &first,
            json!({
                "change": "stated",
                "list": { "files": "listed", "paths": ["Cargo.toml", "src/lib.rs"], "left_out": 0 },
            }),
        ),
        (
            &second,
            json!({
                "change": "moved",
                "added": ["src/api.rs"],
                "gone": ["src/lib.rs"],
                "left_out": 3,
            }),
        ),
        (
            &unavailable,
            json!({
                "change": "stated",
                "list": { "files": "unavailable", "reason": "no worktree is there" },
            }),
        ),
    ];

    let mut held = FileList::Reading;
    for (now, written) in steps {
        let change = held.change_to(now).expect("another list");
        assert_eq!(serde_json::to_value(&change).expect("written"), written);
        let read: FileListChange = serde_json::from_value(written).expect("read");
        assert_eq!(read, change);
        held.apply(change);
        assert_eq!(&held, now);
        assert_eq!(held.change_to(now), None);
    }
}

fn session_tab(id: &str) -> PaneTab {
    PaneTab::Session { id: id.into() }
}

fn laid_out() -> WorkspaceLayout {
    let pane = |id, tabs| {
        PaneTree::Pane(Pane {
            id: PaneId(id),
            tabs,
        })
    };
    WorkspaceLayout {
        workspace: "kp/0.19/authz".parse().expect("an address"),
        root: PaneTree::Split(Box::new(Split {
            id: SplitId(3),
            direction: Direction::Across,
            share: 500_000,
            first: pane(1, vec![session_tab("a1b2c3d4")]),
            second: pane(2, vec![PaneTab::Changes]),
        })),
        closed: ["e5f6a7b8".into()].into(),
    }
}

#[test]
fn the_layout_of_panes_travels_whole() {
    let written = json!({
        "workspace": "kp/0.19/authz",
        "root": { "split": {
            "id": 3,
            "direction": "across",
            "share": 500_000,
            "first": { "pane": { "id": 1, "tabs": [{ "tab": "session", "id": "a1b2c3d4" }] } },
            "second": { "pane": { "id": 2, "tabs": [{ "tab": "changes" }] } },
        } },
        "closed": ["e5f6a7b8"],
    });
    let changed = LayoutChange::LayoutChanged { layout: laid_out() };
    let removed = LayoutChange::LayoutRemoved {
        workspace: laid_out().workspace,
    };
    let new = WorkspaceLayout::new("kp/main".parse().expect("an address"));

    let mut held = LayoutList::default();
    held.apply(LayoutChange::LayoutChanged {
        layout: new.clone(),
    });
    held.apply(changed.clone());
    let both = held.clone();
    held.apply(removed.clone());

    let json = |value: &LayoutChange| serde_json::to_value(value).expect("written");
    assert_eq!(
        json(&changed),
        json!({ "change": "layout-changed", "layout": written })
    );
    assert_eq!(
        json(&removed),
        json!({ "change": "layout-removed", "workspace": "kp/0.19/authz" })
    );
    let read: LayoutChange = serde_json::from_value(json(&changed)).expect("read");
    assert_eq!(read, changed);
    assert_eq!(both.layouts, [new.clone(), laid_out()]);
    assert_eq!(held.layouts, std::slice::from_ref(&new));
    assert_eq!(
        serde_json::to_value(&held).expect("written"),
        json!({ "layouts": [
            { "workspace": "kp/main", "root": { "pane": { "id": 1, "tabs": [] } } },
        ] })
    );
    let every = serde_json::to_value(EveryWorkspace {}).expect("written");
    assert_eq!(every, json!({}));
}

#[test]
fn an_answer_says_its_revision_and_a_list_that_it_was_not_read() {
    let layout = WorkspaceLayout::new("kp/main".parse().expect("an address"));
    let json = json!({ "workspace": "kp/main", "root": { "pane": { "id": 1, "tabs": [] } } });
    let answer = LaidOut {
        run: "9f86d081884c7d65".parse().expect("a run"),
        revision: Revision::INITIAL.next(),
        layout: layout.clone(),
    };
    let mut held = LayoutList {
        layouts: vec![],
        not_read: Some("a bad disk".into()),
    };
    let read = LayoutChange::LayoutsRead {
        layouts: vec![layout.clone()],
    };

    assert_eq!(
        serde_json::to_value(&answer).expect("written"),
        json!({
            "run": "9f86d081884c7d65",
            "revision": Revision::INITIAL.next(),
            "layout": json,
        })
    );
    assert_eq!(
        serde_json::to_value(&held).expect("written"),
        json!({ "layouts": [], "not_read": "a bad disk" })
    );
    assert_eq!(
        serde_json::to_value(&read).expect("written"),
        json!({ "change": "layouts-read", "layouts": [json] })
    );
    held.apply(read);
    assert_eq!(held.layouts, [layout]);
    assert_eq!(held.not_read, None);
}

#[test]
fn a_kind_of_tab_that_a_later_komrade_has_is_read_as_unknown() {
    let written = json!({ "id": 1, "tabs": [
        { "tab": "file", "repository": "github.com/acme/kp", "path": "README.md" },
        { "tab": "changes" },
    ] });

    let read: Pane = serde_json::from_value(written).expect("read");

    assert_eq!(read.tabs, [PaneTab::Unknown, PaneTab::Changes]);
}

#[test]
fn the_deepest_layout_there_is_can_be_read() {
    let mut root = WorkspaceLayout::new("kp/main".parse().expect("an address")).root;
    for id in 0..31 {
        root = PaneTree::Split(Box::new(Split {
            id: SplitId(100 + id),
            direction: Direction::Down,
            share: 1,
            first: root.clone(),
            second: PaneTree::Pane(Pane {
                id: PaneId(200 + id),
                tabs: vec![PaneTab::Changes],
            }),
        }));
    }
    let layout = WorkspaceLayout { root, ..laid_out() };
    let changed = LayoutChange::LayoutChanged { layout };

    let text = serde_json::to_string(&changed).expect("written");

    let read: LayoutChange = serde_json::from_str(&text).expect("read");
    assert_eq!(read, changed);
}

#[test]
fn the_operations_on_a_layout_say_one_change_each() {
    let workspace = laid_out().workspace;
    let place = |tab, at| {
        WorkspacesOperation::PlaceTab(PlaceTab {
            workspace: workspace.clone(),
            sessions: vec!["a1b2c3d4".into()],
            tab,
            at,
        })
    };
    let pane = PaneId(1);
    let before = Some(PaneTab::Changes);
    let in_front = TabPlace::In { pane, before };
    let last = TabPlace::In { pane, before: None };
    let way = Way::Right;
    let operations = [
        (
            place(session_tab("a1b2c3d4"), in_front),
            json!({
                "operation": "place-tab",
                "workspace": "kp/0.19/authz",
                "sessions": ["a1b2c3d4"],
                "tab": { "tab": "session", "id": "a1b2c3d4" },
                "at": { "in": { "pane": 1, "before": { "tab": "changes" } } },
            }),
        ),
        (
            place(PaneTab::Changes, last),
            json!({
                "operation": "place-tab",
                "workspace": "kp/0.19/authz",
                "sessions": ["a1b2c3d4"],
                "tab": { "tab": "changes" },
                "at": { "in": { "pane": 1 } },
            }),
        ),
        (
            place(PaneTab::Changes, TabPlace::Beside { pane, way }),
            json!({
                "operation": "place-tab",
                "workspace": "kp/0.19/authz",
                "sessions": ["a1b2c3d4"],
                "tab": { "tab": "changes" },
                "at": { "beside": { "pane": 1, "way": "right" } },
            }),
        ),
        (
            place(PaneTab::Changes, TabPlace::BesideAll { way: Way::Down }),
            json!({
                "operation": "place-tab",
                "workspace": "kp/0.19/authz",
                "sessions": ["a1b2c3d4"],
                "tab": { "tab": "changes" },
                "at": { "beside-all": { "way": "down" } },
            }),
        ),
        (
            WorkspacesOperation::CloseTab(CloseTab {
                workspace: workspace.clone(),
                sessions: vec![],
                tab: PaneTab::Changes,
            }),
            json!({
                "operation": "close-tab",
                "workspace": "kp/0.19/authz",
                "tab": { "tab": "changes" },
            }),
        ),
        (
            WorkspacesOperation::ShareSplit(ShareSplit {
                workspace: workspace.clone(),
                split: SplitId(3),
                share: 300_000,
            }),
            json!({
                "operation": "share-split",
                "workspace": "kp/0.19/authz",
                "split": 3,
                "share": 300_000,
            }),
        ),
    ];

    for (operation, written) in operations {
        assert_eq!(serde_json::to_value(&operation).expect("written"), written);
        let read: WorkspacesOperation = serde_json::from_value(written).expect("read");
        assert_eq!(read, operation);
    }
    let error = ChangeLayoutError::UnknownSplit { split: SplitId(3) };
    assert_eq!(
        serde_json::to_value(&error).expect("written"),
        json!({ "error": "unknown-split", "split": 3 })
    );
}
