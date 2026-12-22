//! The workspaces of a hub as a state machine, driven by plain function calls.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use komrade_kernel::{Address, FactoryName, MachineName, WorkspaceAddress, WorkspaceName};
use komrade_workspaces::{
    AdoptError, Answer, FoundWorktree, HubFactory, Input, KeptWorkspaces, Output, Request,
    RequestId, Workspace, WorkspaceDir, WorkspaceRepository, WorkspaceStoreError, Workspaces,
    WorkspacesEvent,
};

const PLATFORM: &str = "github.com/acme/platform";

fn name(text: &str) -> FactoryName {
    FactoryName::new(text).expect("a factory name")
}

fn laptop() -> MachineName {
    MachineName::new("laptop").expect("a machine name")
}

fn at(text: &str) -> WorkspaceAddress {
    match text.parse().expect("an address") {
        Address::Workspace { workspace } => workspace,
        other => panic!("no workspace: {other}"),
    }
}

fn worktree(path: &str, branch: &str) -> FoundWorktree {
    FoundWorktree {
        path: path.into(),
        repository: Some(PLATFORM.parse().expect("a repository")),
        branch: Some(branch.parse().expect("a branch")),
    }
}

fn workspace(address: &str, directory: &str, branch: &str) -> Workspace {
    Workspace {
        address: at(address),
        machine: laptop(),
        directory: WorkspaceDir::new(Path::new(directory)).expect("a directory"),
        repositories: vec![WorkspaceRepository {
            repository: PLATFORM.parse().expect("a repository"),
            branches: vec![branch.parse().expect("a branch")],
        }],
    }
}

fn stated(factory: &str, directory: &str) -> Input {
    Input::FactoryStated {
        factory: HubFactory {
            name: name(factory),
            directory: Some(directory.into()),
        },
    }
}

fn loaded(factory: &str, kept: KeptWorkspaces) -> Input {
    Input::Loaded {
        factory: name(factory),
        loaded: Ok(kept),
    }
}

fn adopt(id: u64, path: &str, called: Option<&str>) -> Input {
    Input::Asked {
        id: RequestId::new(id),
        request: Request::Adopt {
            path: path.into(),
            name: called.map(|called| WorkspaceName::new(called).expect("a name")),
        },
    }
}

/// The hub of `kp`, at `/git/kp`, which keeps `kept`, on a machine that found `worktrees`.
fn hub(kept: KeptWorkspaces, worktrees: Vec<FoundWorktree>) -> Workspaces {
    let mut hub = Workspaces::new(laptop());
    hub.handle(stated("kp", "/git/kp"));
    hub.handle(loaded("kp", kept));
    hub.handle(Input::Found { worktrees });
    hub
}

/// The error that adopting `path` under `called` is refused with at once.
fn refused(hub: &mut Workspaces, path: &str, called: Option<&str>) -> AdoptError {
    match hub.handle(adopt(9, path, called)).as_slice() {
        [
            Output::Answer {
                answer: Answer::Adopted(Err(error)),
                ..
            },
        ] => error.clone(),
        other => panic!("not refused: {other:?}"),
    }
}

fn discovered(hub: &Workspaces) -> Vec<(PathBuf, Option<String>)> {
    hub.discovered()
        .map(|found| {
            (
                found.worktree.path,
                found.proposed.map(|address| address.to_string()),
            )
        })
        .collect()
}

#[test]
fn a_discovered_worktree_is_a_workspace_once_it_was_adopted_and_kept() {
    let mut hub = hub(
        KeptWorkspaces::default(),
        vec![worktree("/git/kp/0.19/feat_authz", "feat/authz")],
    );
    let id = RequestId::new(1);
    let authz = workspace("kp/0.19/feat-authz", "0.19/feat_authz", "feat/authz");

    let before = discovered(&hub);
    let saving = hub.handle(adopt(1, "/git/kp/0.19/feat_authz", None));
    let while_saving = hub.of_factory(&name("kp")).count();
    let kept = hub.handle(Input::Saved { id, saved: Ok(()) });

    assert_eq!(
        before,
        [(
            "/git/kp/0.19/feat_authz".into(),
            Some("kp/0.19/feat-authz".into())
        )]
    );
    assert_eq!(
        saving,
        [Output::Save {
            id,
            workspace: authz.clone()
        }]
    );
    assert_eq!(while_saving, 0);
    assert_eq!(
        kept,
        [
            Output::Emit(WorkspacesEvent::WorkspacePlaced {
                workspace: authz.clone()
            }),
            Output::Answer {
                id,
                answer: Answer::Adopted(Ok(authz.clone()))
            },
        ]
    );
    assert_eq!(hub.of_factory(&name("kp")).collect::<Vec<_>>(), [&authz]);
    assert_eq!(discovered(&hub), []);
}

#[test]
fn an_adopted_worktree_is_found_again_after_a_restart_under_the_name_i_set() {
    let kept = KeptWorkspaces {
        workspaces: vec![workspace("kp/0.19/authz", "0.19/feat_authz", "feat/authz")],
        retired: BTreeSet::new(),
    };

    // Another branch is checked out there now.
    let hub = hub(
        kept,
        vec![
            worktree("/git/kp/0.19/feat_authz", "other"),
            worktree("/git/kp/main", "main"),
        ],
    );

    assert_eq!(
        discovered(&hub),
        [("/git/kp/main".into(), Some("kp/main".into()))]
    );
}

#[test]
fn a_name_that_is_taken_or_was_once_is_refused_in_its_folder_alone() {
    let kept = KeptWorkspaces {
        workspaces: vec![workspace("kp/0.19/main", "0.19/main", "0.19")],
        retired: BTreeSet::from([at("kp/0.19/old")]),
    };
    let mut hub = hub(
        kept,
        vec![
            worktree("/git/kp/0.19/next", "next"),
            worktree("/git/kp/0.20/main", "0.20"),
        ],
    );

    let taken = refused(&mut hub, "/git/kp/0.19/next", Some("main"));
    let retired = refused(&mut hub, "/git/kp/0.19/next", Some("old"));
    let elsewhere = hub.handle(adopt(1, "/git/kp/0.20/main", None));

    assert_eq!(
        taken,
        AdoptError::NameTaken {
            workspace: at("kp/0.19/main")
        }
    );
    assert_eq!(
        retired,
        AdoptError::NameTaken {
            workspace: at("kp/0.19/old")
        }
    );
    assert!(matches!(elsewhere.as_slice(), [Output::Save { .. }]));
}

#[test]
fn what_cannot_be_adopted_is_refused_and_says_why() {
    let kept = KeptWorkspaces {
        workspaces: vec![workspace("kp/main", "main", "main")],
        retired: BTreeSet::new(),
    };
    let mut hub = hub(
        kept,
        vec![
            worktree("/git/kp/main", "main"),
            worktree("/git/kp/second", "main"),
            worktree("/git/kp/104-control", "control"),
            worktree("/git/notes", "notes"),
        ],
    );

    assert_eq!(
        refused(&mut hub, "/git/kp/nowhere", None),
        AdoptError::NoWorktree {
            path: "/git/kp/nowhere".into()
        }
    );
    assert_eq!(
        refused(&mut hub, "/git/notes", None),
        AdoptError::NoFactory {
            path: "/git/notes".into()
        }
    );
    assert_eq!(
        refused(&mut hub, "/git/kp/main", Some("again")),
        AdoptError::Adopted {
            path: "/git/kp/main".into(),
            workspace: at("kp/main"),
        }
    );
    assert_eq!(
        refused(&mut hub, "/git/kp/second", None),
        AdoptError::BranchTaken {
            branch: "main".parse().expect("a branch"),
            workspace: at("kp/main"),
        }
    );
    assert_eq!(
        refused(&mut hub, "/git/kp/104-control", None),
        AdoptError::NoName {
            path: "/git/kp/104-control".into()
        }
    );
    assert_eq!(
        hub.outside().map(|found| &found.path).collect::<Vec<_>>(),
        [Path::new("/git/notes")]
    );
}

#[test]
fn a_worktree_is_of_the_factory_with_the_deepest_directory_around_it() {
    let mut hub = hub(
        KeptWorkspaces::default(),
        vec![worktree("/git/kp/docs/main", "main")],
    );
    hub.handle(stated("kp-docs", "/git/kp/docs"));

    let loading = discovered(&hub);
    hub.handle(loaded("kp-docs", KeptWorkspaces::default()));

    assert_eq!(loading, [], "what is not read yet may be a workspace");
    assert_eq!(
        discovered(&hub),
        [("/git/kp/docs/main".into(), Some("kp-docs/main".into()))]
    );
}

#[test]
fn no_name_is_handed_out_before_what_was_kept_is_known() {
    let mut hub = Workspaces::new(laptop());
    let lost = WorkspaceStoreError {
        reason: "the disk is gone".into(),
    };

    let asked_for = hub.handle(stated("kp", "/git/kp"));
    hub.handle(Input::Found {
        worktrees: vec![worktree("/git/kp/main", "main")],
    });
    let early = refused(&mut hub, "/git/kp/main", None);
    hub.handle(Input::Loaded {
        factory: name("kp"),
        loaded: Err(lost.clone()),
    });
    let unavailable = refused(&mut hub, "/git/kp/main", None);

    assert_eq!(
        asked_for,
        [Output::Load {
            factory: name("kp")
        }]
    );
    assert_eq!(
        early,
        AdoptError::NotLoaded {
            factory: name("kp")
        }
    );
    assert_eq!(
        unavailable,
        AdoptError::Unavailable {
            factory: name("kp"),
            error: lost,
        }
    );
}

#[test]
fn a_workspace_that_is_not_kept_is_refused_and_the_next_request_goes_on() {
    let mut hub = hub(
        KeptWorkspaces::default(),
        vec![worktree("/git/kp/main", "main")],
    );
    let lost = WorkspaceStoreError {
        reason: "the disk is full".into(),
    };

    hub.handle(adopt(1, "/git/kp/main", None));
    let waits = hub.handle(adopt(2, "/git/kp/main", Some("trunk")));
    let then = hub.handle(Input::Saved {
        id: RequestId::new(1),
        saved: Err(lost.clone()),
    });

    assert_eq!(waits, []);
    assert_eq!(
        then,
        [
            Output::Answer {
                id: RequestId::new(1),
                answer: Answer::Adopted(Err(AdoptError::NotKept { error: lost })),
            },
            Output::Save {
                id: RequestId::new(2),
                workspace: workspace("kp/trunk", "main", "main"),
            },
        ]
    );
}

#[test]
fn the_directory_of_a_factory_may_be_a_worktree_itself() {
    let mut hub = hub(KeptWorkspaces::default(), vec![worktree("/git/kp", "main")]);

    let saving = hub.handle(adopt(1, "/git/kp", Some("main")));
    hub.handle(Input::Saved {
        id: RequestId::new(1),
        saved: Ok(()),
    });

    assert_eq!(
        saving,
        [Output::Save {
            id: RequestId::new(1),
            workspace: workspace("kp/main", "", "main"),
        }]
    );
    assert_eq!(discovered(&hub), []);
}
