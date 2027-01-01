//! The workspaces of a hub as a state machine, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, AskedBy, MachineName, ProjectName, WorkspaceAddress, WorkspaceName};
use komrade_workspaces::{
    AdoptError, AgentIs, Answer, BranchNaming, Consent, End, EndWorkspaceError, EnrollError,
    FoundCheckouts, FoundWorktree, HubProject, IfWorkIsLost, Input, KeptWorkspaces, Layout,
    LeftInError, MayEnd, Occupant, Output, Placed, Placement, Premises, ProjectUnavailable,
    ReadOccupantsError, RemoveWorktreeError, RenameWorkspaceError, Request, RequestId, ToGiveUp,
    Unfinished, WorkAt, WorkToLose, Workspace, WorkspaceDir, WorkspaceRepository,
    WorkspaceStoreError, WorkspaceTitle, WorkspaceTitleError, Workspaces, WorkspacesEvent,
    WorktreeKind, WorktreeToRemove,
};
use komrade_workspaces_conformance::{a_workspace, changed};

const PLATFORM: &str = "github.com/acme/platform";

/// The moment at which everything here happens.
fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_900_000_000, 0).expect("a moment")
}

/// These are part of the workspace that the request `id` is about.
fn there(id: RequestId, occupants: impl IntoIterator<Item = (Occupant, AgentIs)>) -> Input {
    Input::OccupantsOfRead {
        id,
        occupants: Ok(occupants.into_iter().collect()),
    }
}

trait Hears {
    /// What follows from `input`, but for the tree, which `tests/tree.rs` looks at. Nothing runs in any workspace.
    fn hears(&mut self, input: Input) -> Vec<Output>;
}

impl Hears for Workspaces {
    fn hears(&mut self, input: Input) -> Vec<Output> {
        let mut outputs = self.handle(input, now());
        outputs
            .retain(|output| !matches!(output, Output::Emit(WorkspacesEvent::TreeStated { .. })));
        match outputs.as_slice() {
            [Output::ReadOccupantsOf { id, .. }] => self.hears(there(*id, [])),
            _ => outputs,
        }
    }
}

fn name(text: &str) -> ProjectName {
    ProjectName::new(text).expect("a project name")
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
        origin: Some("git@github.com:acme/platform.git".parse().expect("a URL")),
        branch: Some(branch.parse().expect("a branch")),
        kind: WorktreeKind::Linked,
    }
}

fn workspace(address: &str, directory: &str, branch: &str) -> Workspace {
    a_workspace(address, |it| {
        it.placement = Placement::Machine { machine: laptop() };
        it.directory = WorkspaceDir::new(Path::new(directory)).expect("a directory");
        it.repositories = vec![WorkspaceRepository {
            repository: PLATFORM.parse().expect("a repository"),
            branches: vec![branch.parse().expect("a branch")],
            base: None,
        }];
        it.placed_at = Some(now());
    })
}

/// The hub has the projects `named`, each in its directory.
fn stated(named: &[(&str, &str)]) -> Input {
    let projects = named
        .iter()
        .map(|(project, directory)| HubProject {
            codes: BTreeMap::new(),
            name: name(project),
            aliases: BTreeSet::new(),
            directory: Some(directory.into()),
            repositories: BTreeSet::new(),
            default_repositories: BTreeSet::new(),
        })
        .collect();
    Input::ProjectsStated {
        projects,
        elsewhere: BTreeMap::new(),
    }
}

fn loaded(project: &str, kept: KeptWorkspaces) -> Input {
    Input::Loaded {
        project: name(project),
        loaded: Ok(kept),
    }
}

fn found(worktrees: Vec<FoundWorktree>) -> Input {
    found_in("/git/kp", worktrees)
}

fn found_in(directory: &str, worktrees: Vec<FoundWorktree>) -> Input {
    Input::Found {
        directory: directory.into(),
        checkouts: FoundCheckouts {
            worktrees,
            ..FoundCheckouts::default()
        },
    }
}

fn search(directory: &str) -> Output {
    Output::Search {
        directory: directory.into(),
        projects: vec![directory.into()],
    }
}

fn adopt(id: u64, path: &str, called: Option<&str>) -> Input {
    Input::Asked {
        id: RequestId::new(id),
        asked_by: AskedBy::Me,
        request: Request::Adopt {
            path: path.into(),
            name: called.map(|called| WorkspaceName::new(called).expect("a name")),
        },
    }
}

/// The hub of `kp`, at `/git/kp`, which keeps `kept`, on a machine that found `worktrees`.
fn hub(kept: KeptWorkspaces, worktrees: Vec<FoundWorktree>) -> Workspaces {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    hub.hears(stated(&[("kp", "/git/kp")]));
    hub.hears(loaded("kp", kept));
    hub.hears(found(worktrees));
    hub
}

/// The error that adopting `path` under `called` is refused with at once.
fn refused(hub: &mut Workspaces, path: &str, called: Option<&str>) -> AdoptError {
    match hub.hears(adopt(9, path, called)).as_slice() {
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
    let saving = hub.hears(adopt(1, "/git/kp/0.19/feat_authz", None));
    let while_saving = hub.of_project(&name("kp")).count();
    let kept = hub.hears(Input::Saved { id, saved: Ok(()) });
    let enrolled = hub.hears(Input::Enrolled {
        id,
        enrolled: Ok(()),
    });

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
                workspace: authz.clone(),
                how: Placed::Adopted,
                asked_by: AskedBy::Me,
            }),
            Output::Enroll {
                id,
                workspace: authz.parts().address.clone(),
                directory: "/git/kp/0.19/feat_authz".into(),
            },
        ]
    );
    assert_eq!(
        enrolled,
        [Output::Answer {
            id,
            answer: Answer::Adopted(Ok(authz.clone()))
        }]
    );
    assert_eq!(hub.of_project(&name("kp")).collect::<Vec<_>>(), [&authz]);
    assert_eq!(discovered(&hub), []);
}

#[test]
fn an_adoption_whose_sessions_were_not_kept_says_so_and_nothing_ends_before_its_answer() {
    let mut hub = hub(
        KeptWorkspaces::default(),
        vec![worktree("/git/kp/feat", "feat")],
    );
    let id = RequestId::new(1);
    let error = EnrollError {
        reason: "the disk is full".into(),
    };

    hub.hears(adopt(1, "/git/kp/feat", None));
    hub.hears(Input::Saved { id, saved: Ok(()) });
    let request = Request::End {
        workspace: at("kp/feat"),
        how: End::Remove,
        consent: Consent::default(),
        caller: None,
    };
    let ending = RequestId::new(2);
    let waits = hub.hears(Input::Asked {
        id: ending,
        asked_by: AskedBy::Me,
        request,
    });
    let then = hub.hears(Input::Enrolled {
        id,
        enrolled: Err(error.clone()),
    });

    assert_eq!(waits, []);
    assert_eq!(
        then,
        [
            Output::Answer {
                id,
                answer: Answer::Adopted(Err(AdoptError::NotEnrolled {
                    workspace: at("kp/feat"),
                    error,
                })),
            },
            Output::ReadWork {
                id: ending,
                worktrees: vec!["/git/kp/feat".into()],
                within: "/git/kp".into(),
                places: [("/git/kp/feat".into(), at("kp/feat"))].into(),
            },
        ]
    );
}

#[test]
fn what_is_said_of_a_workspace_names_whoever_asked_for_it_also_while_another_one_waits() {
    let claude = AskedBy::Session {
        id: "a1b2c3d4".into(),
        address: Some(Box::new("claude@kp/main".parse().expect("an address"))),
    };
    let feat = worktree("/git/kp/feat", "feat");
    let mut hub = hub(KeptWorkspaces::default(), vec![feat]);
    let (its, mine) = (RequestId::new(1), RequestId::new(2));
    let asked = |id, asked_by, request| Input::Asked {
        id,
        asked_by,
        request,
    };
    let adopt = Request::Adopt {
        path: "/git/kp/feat".into(),
        name: None,
    };
    let remove = Request::End {
        workspace: at("kp/feat"),
        how: End::Remove,
        consent: Consent::default(),
        caller: None,
    };
    let said_by = |outputs: Vec<Output>| {
        let said = outputs.into_iter().filter_map(|output| match output {
            Output::Emit(WorkspacesEvent::WorkspacePlaced { asked_by, .. }) => {
                Some(("placed", asked_by))
            }
            Output::Vacate { asked_by, .. } => Some(("vacates", asked_by)),
            Output::Emit(WorkspacesEvent::WorkspaceRemoved { asked_by, .. }) => {
                Some(("removed", asked_by))
            }
            _ => None,
        });
        said.collect::<Vec<_>>()
    };

    let mut said = Vec::new();
    for input in [
        asked(its, claude.clone(), adopt),
        // It waits until the adoption is answered.
        asked(mine, AskedBy::Me, remove),
        Input::Saved {
            id: its,
            saved: Ok(()),
        },
        Input::Enrolled {
            id: its,
            enrolled: Ok(()),
        },
        Input::WorkRead {
            id: mine,
            work: vec![Ok(WorkAt {
                path: "/git/kp/feat".into(),
                branch: Some("feat".parse().expect("a branch")),
                ..work_at_authz(0)
            })],
        },
        Input::Saved {
            id: mine,
            saved: Ok(()),
        },
        Input::Vacated {
            id: mine,
            vacated: Ok(()),
        },
        Input::WorktreesRemoved {
            id: mine,
            left: None,
            failed: vec![],
        },
        Input::Forgotten {
            id: mine,
            forgotten: Ok(()),
        },
    ] {
        said.extend(said_by(hub.hears(input)));
    }

    assert_eq!(
        said,
        [
            ("placed", claude),
            ("vacates", AskedBy::Me),
            ("removed", AskedBy::Me),
        ]
    );
}

#[test]
fn an_adopted_worktree_is_found_again_after_a_restart_under_the_name_i_set() {
    let kept = KeptWorkspaces {
        workspaces: vec![workspace("kp/0.19/authz", "0.19/feat_authz", "feat/authz")],
        retired: BTreeSet::new(),
        ..KeptWorkspaces::default()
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
        ..KeptWorkspaces::default()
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
    let elsewhere = hub.hears(adopt(1, "/git/kp/0.20/main", None));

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
        ..KeptWorkspaces::default()
    };
    let mut hub = hub(
        kept,
        vec![
            worktree("/git/kp/main", "main"),
            worktree("/git/kp/second", "main"),
            worktree("/git/kp/___", "control"),
            worktree("/git/notes", "notes"),
        ],
    );

    assert_eq!(
        refused(&mut hub, "/git/notes", None),
        AdoptError::NoProject {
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
        refused(&mut hub, "/git/kp/___", None),
        AdoptError::NoName {
            path: "/git/kp/___".into()
        }
    );
    assert_eq!(
        hub.outside()
            .map(|found| found.worktree.path)
            .collect::<Vec<_>>(),
        [Path::new("/git/notes")]
    );
}

#[test]
fn a_worktree_on_the_branch_of_an_archived_workspace_is_adopted() {
    let archived = changed(workspace("kp/login", "login", "login"), |it| {
        it.archived_at = Some(now());
    });
    let half_archived = changed(workspace("kp/going", "going", "going"), |it| {
        it.archived_at = Some(now());
        it.unfinished = Some(Unfinished::Ending {
            if_work_is_lost: IfWorkIsLost::Refuse,
        });
    });
    let kept = KeptWorkspaces {
        workspaces: vec![archived, half_archived],
        ..KeptWorkspaces::default()
    };
    let again = vec![
        worktree("/git/kp/login-2", "login"),
        worktree("/git/kp/going-2", "going"),
    ];
    let mut hub = hub(kept, again);

    assert_eq!(
        refused(&mut hub, "/git/kp/going-2", None),
        AdoptError::BranchTaken {
            branch: "going".parse().expect("a branch"),
            workspace: at("kp/going"),
        },
        "it may still have it"
    );
    let adopted = hub.hears(adopt(2, "/git/kp/login-2", None));
    assert!(
        matches!(adopted.as_slice(), [Output::Save { .. }]),
        "{adopted:?}"
    );
}

#[test]
fn a_worktree_is_of_the_project_with_the_deepest_directory_around_it() {
    let mut hub = hub(
        KeptWorkspaces::default(),
        vec![worktree("/git/kp/docs/main", "main")],
    );
    hub.hears(stated(&[("kp", "/git/kp"), ("kp-docs", "/git/kp/docs")]));

    let loading = discovered(&hub);
    hub.hears(loaded("kp-docs", KeptWorkspaces::default()));

    assert_eq!(loading, [], "what is not read yet may be a workspace");
    assert_eq!(
        discovered(&hub),
        [("/git/kp/docs/main".into(), Some("kp-docs/main".into()))]
    );
}

#[test]
fn no_name_is_handed_out_before_what_was_kept_is_known() {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    let lost = WorkspaceStoreError {
        reason: "the disk is gone".into(),
    };

    let asked_for = hub.hears(stated(&[("kp", "/git/kp")]));
    hub.hears(found(vec![worktree("/git/kp/main", "main")]));
    let early = refused(&mut hub, "/git/kp/main", None);
    hub.hears(Input::Loaded {
        project: name("kp"),
        loaded: Err(lost.clone()),
    });
    let unavailable = refused(&mut hub, "/git/kp/main", None);

    assert_eq!(
        asked_for,
        [
            Output::Load {
                project: name("kp")
            },
            search("/git/kp"),
        ]
    );
    assert_eq!(
        early,
        AdoptError::NotLoaded {
            project: name("kp")
        }
    );
    assert_eq!(
        unavailable,
        AdoptError::Unavailable {
            project: name("kp"),
            error: ProjectUnavailable::NotKept { error: lost },
        }
    );
}

#[test]
fn a_worktree_that_cannot_be_read_is_not_said_to_be_missing() {
    let mut hub = hub(KeptWorkspaces::default(), vec![]);
    let mut adopted = |path: &str, checkouts: FoundCheckouts| {
        assert_eq!(hub.hears(adopt(1, path, None)), [search("/git/kp")]);
        let outputs = hub.hears(Input::Found {
            directory: "/git/kp".into(),
            checkouts,
        });
        match outputs.as_slice() {
            [
                Output::Answer {
                    answer: Answer::Adopted(Err(error)),
                    ..
                },
            ] => error.clone(),
            other => panic!("not refused: {other:?}"),
        }
    };
    let reason = "Permission denied".to_owned();
    let unread = |path: &str| BTreeMap::from([(path.into(), reason.clone())]);
    let below = |directory: &str| FoundCheckouts {
        unreadable: unread(directory),
        ..FoundCheckouts::default()
    };

    let closed = adopted("/git/kp/0.19/authz", below("/git/kp/0.19"));
    let broken = adopted(
        "/git/kp/authz",
        FoundCheckouts {
            broken: unread("/git/kp/authz"),
            ..FoundCheckouts::default()
        },
    );
    let missing = adopted("/git/kp/authz", below("/git/kp"));

    assert_eq!(
        closed,
        AdoptError::NotRead {
            path: "/git/kp/0.19".into(),
            reason: reason.clone(),
        }
    );
    assert_eq!(
        broken,
        AdoptError::NotRead {
            path: "/git/kp/authz".into(),
            reason: reason.clone(),
        }
    );
    assert_eq!(
        missing,
        AdoptError::Unavailable {
            project: name("kp"),
            error: ProjectUnavailable::NotSearched {
                path: "/git/kp".into(),
                reason: reason.clone(),
            },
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

    hub.hears(adopt(1, "/git/kp/main", None));
    let waits = hub.hears(adopt(2, "/git/kp/main", Some("trunk")));
    let then = hub.hears(Input::Saved {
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
fn the_directory_of_a_project_may_be_a_worktree_itself() {
    let mut hub = hub(KeptWorkspaces::default(), vec![worktree("/git/kp", "main")]);

    let saving = hub.hears(adopt(1, "/git/kp", Some("main")));
    hub.hears(Input::Saved {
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

const AUTHZ: &str = "/git/kp/0.19/authz";

/// The hub of `kp`, which keeps the workspace `kp/0.19/authz`, whose worktree is found as `kind`.
fn hub_of_authz(kind: WorktreeKind) -> (Workspaces, Workspace) {
    let authz = workspace("kp/0.19/authz", "0.19/authz", "feat/authz");
    let kept = KeptWorkspaces {
        workspaces: vec![authz.clone()],
        retired: BTreeSet::new(),
        ..KeptWorkspaces::default()
    };
    let found = FoundWorktree {
        kind,
        ..worktree(AUTHZ, "feat/authz")
    };
    (hub(kept, vec![found]), authz)
}

const END: RequestId = RequestId::new(5);

fn end(how: End, consent: Consent) -> Input {
    Input::Asked {
        id: END,
        asked_by: AskedBy::Me,
        request: Request::End {
            workspace: at("kp/0.19/authz"),
            how,
            consent,
            caller: None,
        },
    }
}

fn to_lose_authz() -> Consent {
    Consent {
        lose_work: BTreeSet::from([AUTHZ.into()]),
        ..Consent::default()
    }
}

fn work_read(uncommitted: usize) -> Input {
    Input::WorkRead {
        id: END,
        work: vec![Ok(work_at_authz(uncommitted))],
    }
}

fn work_at_authz(uncommitted: usize) -> WorkAt {
    WorkAt {
        path: AUTHZ.into(),
        is_there: true,
        repository: Some(PLATFORM.parse().expect("a repository")),
        branch: Some("feat/authz".parse().expect("a branch")),
        head: None,
        work: WorkToLose {
            uncommitted,
            unpushed: 0,
            only_tagged: 0,
        },
        nested: Vec::new(),
        worktrees: BTreeSet::new(),
    }
}

fn ended(ended: Result<Workspace, EndWorkspaceError>) -> Output {
    Output::Answer {
        id: END,
        answer: Answer::Ended(ended),
    }
}

#[test]
fn a_workspace_is_removed_once_its_worktrees_are_and_its_name_stays_taken() {
    let (mut hub, authz) = hub_of_authz(WorktreeKind::Linked);
    let going = changed(authz, |it| {
        it.metadata.delete(now());
        it.unfinished = Some(Unfinished::Ending {
            if_work_is_lost: IfWorkIsLost::Refuse,
        });
    });
    let gone = changed(going.clone(), |it| it.metadata.finalizers.clear());

    let steps = [
        end(End::Remove, Consent::default()),
        work_read(0),
        Input::Saved {
            id: END,
            saved: Ok(()),
        },
        Input::Vacated {
            id: END,
            vacated: Ok(()),
        },
        Input::WorktreesRemoved {
            id: END,
            left: None,
            failed: vec![],
        },
        Input::Forgotten {
            id: END,
            forgotten: Ok(()),
        },
    ]
    .map(|input| hub.hears(input));

    assert_eq!(
        steps,
        [
            vec![Output::ReadWork {
                id: END,
                worktrees: vec![AUTHZ.into()],
                within: "/git/kp".into(),
                places: [(AUTHZ.into(), at("kp/0.19/authz"))].into(),
            }],
            vec![Output::Save {
                id: END,
                workspace: going,
            }],
            vec![Output::Vacate {
                id: END,
                workspace: at("kp/0.19/authz"),
                premises: premises_of_authz(),
                may_end: MayEnd::UnlessItWorks {
                    agreed: BTreeSet::new()
                },
                caller: None,
                asked_by: AskedBy::Me,
            }],
            vec![Output::RemoveWorktrees {
                id: END,
                worktrees: vec![WorktreeToRemove {
                    path: AUTHZ.into(),
                    if_work_is_lost: IfWorkIsLost::Refuse,
                    named: BTreeSet::new(),
                    merged_at: None,
                }],
                within: "/git/kp".into(),
                directory_above: None,
            }],
            vec![Output::Forget {
                id: END,
                workspace: at("kp/0.19/authz"),
            }],
            vec![
                Output::Emit(WorkspacesEvent::WorkspaceRemoved {
                    workspace: gone.clone(),
                    asked_by: AskedBy::Me,
                }),
                ended(Ok(gone)),
            ],
        ]
    );
    assert_eq!(hub.of_project(&name("kp")).count(), 0);
    assert_eq!(discovered(&hub), []);
    hub.hears(found(vec![worktree(AUTHZ, "feat/again")]));
    assert_eq!(
        refused(&mut hub, AUTHZ, None),
        AdoptError::NameTaken {
            workspace: at("kp/0.19/authz")
        }
    );
}

#[test]
fn an_archived_workspace_loses_its_worktrees_and_stays_at_its_hub() {
    let (mut hub, authz) = hub_of_authz(WorktreeKind::Linked);
    let archived = changed(authz, |it| it.archived_at = Some(now()));

    hub.hears(end(End::Archive, Consent::default()));
    hub.hears(work_read(0));
    hub.hears(Input::Saved {
        id: END,
        saved: Ok(()),
    });
    hub.hears(Input::Vacated {
        id: END,
        vacated: Ok(()),
    });
    hub.hears(Input::WorktreesRemoved {
        id: END,
        left: None,
        failed: vec![],
    });
    let done = hub.hears(Input::Saved {
        id: END,
        saved: Ok(()),
    });

    assert_eq!(
        done,
        [
            Output::Emit(WorkspacesEvent::WorkspaceArchived {
                workspace: archived.clone(),
                asked_by: AskedBy::Me,
            }),
            ended(Ok(archived.clone())),
        ]
    );
    assert_eq!(hub.of_project(&name("kp")).collect::<Vec<_>>(), [&archived]);
}

#[test]
fn a_workspace_with_work_that_is_nowhere_else_stays_as_it_was_unless_told_to_lose_it() {
    let (mut hub, authz) = hub_of_authz(WorktreeKind::Linked);

    hub.hears(end(End::Remove, Consent::default()));
    let refused = hub.hears(work_read(2));
    let unchanged = hub.of_project(&name("kp")).cloned().collect::<Vec<_>>();
    hub.hears(end(End::Remove, to_lose_authz()));
    let forced = hub.hears(work_read(2));

    assert_eq!(
        refused,
        [ended(Err(EndWorkspaceError::ConsentNeeded {
            workspace: at("kp/0.19/authz"),
            to_give_up: Box::new(ToGiveUp {
                work: vec![work_at_authz(2)],
                ..ToGiveUp::default()
            }),
            unfinished: None,
        }))]
    );
    assert_eq!(unchanged, [authz]);
    assert!(
        matches!(forced.as_slice(), [Output::Save { .. }]),
        "{forced:?}"
    );
}

fn premises_of_authz() -> Premises {
    Premises {
        directory: Some(AUTHZ.into()),
        worktrees: vec![AUTHZ.into()],
        of_others: vec![],
    }
}

fn occupant(id: &str, agent: AgentIs) -> (Occupant, AgentIs) {
    let occupant = Occupant {
        id: id.into(),
        name: format!("kp/0.19/authz/{id}"),
    };
    (occupant, agent)
}

/// What the end of `kp/0.19/authz` comes to with this `consent`, when these are in it by then, and its worktree holds
/// `uncommitted` files.
fn ending_with(
    hub: &mut Workspaces,
    how: End,
    consent: Consent,
    uncommitted: usize,
    occupants: &[(Occupant, AgentIs)],
) -> Vec<Output> {
    hub.handle(end(how, consent), now());
    let asked = hub.handle(work_read(uncommitted), now());
    assert_eq!(
        asked,
        [Output::ReadOccupantsOf {
            id: END,
            workspace: at("kp/0.19/authz"),
            premises: premises_of_authz(),
        }]
    );
    hub.handle(there(END, occupants.iter().cloned()), now())
}

fn to_end(sessions: &[&str]) -> Consent {
    Consent {
        end_sessions: sessions.iter().map(|id| (*id).into()).collect(),
        ..Consent::default()
    }
}

fn needs(to_give_up: ToGiveUp) -> Output {
    ended(Err(EndWorkspaceError::ConsentNeeded {
        workspace: at("kp/0.19/authz"),
        to_give_up: Box::new(to_give_up),
        unfinished: None,
    }))
}

#[test]
fn an_agent_that_works_holds_back_the_end_together_with_the_work_that_would_be_lost() {
    let claude = occupant("claude", AgentIs::Working);
    let docs = occupant("docs", AgentIs::NotKnown);
    let shell = occupant("shell", AgentIs::NotWorking);
    for how in [End::Archive, End::Remove] {
        let (mut hub, authz) = hub_of_authz(WorktreeKind::Linked);

        let there = [claude.clone(), docs.clone(), shell.clone()];
        let refused = ending_with(&mut hub, how, Consent::default(), 2, &there);
        // To lose the work is no word that the agent may be cut off, and the other way around.
        let of_one = [to_lose_authz(), to_end(&["claude"])]
            .map(|consent| ending_with(&mut hub, how, consent, 2, &there));
        let unchanged: Vec<_> = hub.of_project(&name("kp")).cloned().collect();
        let both = Consent {
            end_sessions: to_end(&["claude"]).end_sessions,
            ..to_lose_authz()
        };
        let goes_on = ending_with(&mut hub, how, both, 2, &there);

        let everything = [needs(ToGiveUp {
            work: vec![work_at_authz(2)],
            working: [claude.0.clone()].into(),
            may_work: [docs.0.clone()].into(),
            ..ToGiveUp::default()
        })];
        assert_eq!(refused, everything);
        assert_eq!(of_one, [everything.to_vec(), everything.to_vec()]);
        assert_eq!(unchanged, [authz]);
        assert!(
            matches!(goes_on.as_slice(), [Output::Save { .. }]),
            "{goes_on:?}"
        );
    }
}

#[test]
fn whoever_vacates_a_workspace_is_told_which_sessions_i_agreed_to_and_where_they_were_looked_for() {
    let (mut hub, _) = hub_of_authz(WorktreeKind::Linked);
    let consent = to_end(&["claude"]);
    let agreed = consent.end_sessions.clone();
    let there = [occupant("claude", AgentIs::Working)];

    ending_with(&mut hub, End::Remove, consent, 0, &there);
    let saved = Input::Saved {
        id: END,
        saved: Ok(()),
    };
    let vacating = hub.hears(saved);

    assert_eq!(
        vacating,
        [Output::Vacate {
            id: END,
            workspace: at("kp/0.19/authz"),
            premises: premises_of_authz(),
            may_end: MayEnd::UnlessItWorks { agreed },
            caller: None,
            asked_by: AskedBy::Me,
        }]
    );
}

#[test]
fn an_agent_that_does_not_work_or_is_not_known_holds_nothing_back() {
    let (mut hub, _) = hub_of_authz(WorktreeKind::Linked);
    let there = [
        occupant("docs", AgentIs::NotKnown),
        occupant("shell", AgentIs::NotWorking),
    ];

    let goes_on = ending_with(&mut hub, End::Remove, Consent::default(), 0, &there);

    assert!(
        matches!(goes_on.as_slice(), [Output::Save { .. }]),
        "{goes_on:?}"
    );
}

#[test]
fn an_agent_that_works_by_the_time_that_i_agreed_to_another_one_is_refused_again() {
    let (mut hub, _) = hub_of_authz(WorktreeKind::Linked);
    let claude = occupant("claude", AgentIs::Working);
    let docs = occupant("docs", AgentIs::Working);

    let refused = ending_with(
        &mut hub,
        End::Remove,
        to_end(&["claude"]),
        0,
        &[claude.clone(), docs.clone()],
    );

    let both = ToGiveUp {
        working: [claude.0, docs.0].into(),
        ..ToGiveUp::default()
    };
    assert_eq!(refused, [needs(both)]);
}

#[test]
fn a_workspace_stays_as_it_was_when_nobody_can_say_what_runs_in_it() {
    let (mut hub, authz) = hub_of_authz(WorktreeKind::Linked);
    let error = ReadOccupantsError {
        reason: "the sessions could not be listed".into(),
    };

    hub.handle(end(End::Remove, to_lose_authz()), now());
    hub.handle(work_read(0), now());
    let occupants = Err(error.clone());
    let refused = hub.handle(Input::OccupantsOfRead { id: END, occupants }, now());

    assert_eq!(
        refused,
        [ended(Err(EndWorkspaceError::OccupantsNotRead {
            workspace: at("kp/0.19/authz"),
            error,
        }))]
    );
    assert_eq!(hub.of_project(&name("kp")).collect::<Vec<_>>(), [&authz]);
}

#[test]
fn a_workspace_whose_worktree_stays_stays_too_and_asking_again_goes_on() {
    let (mut hub, _) = hub_of_authz(WorktreeKind::Linked);
    let error = RemoveWorktreeError::NotRemoved {
        path: AUTHZ.into(),
        reason: "it is locked".into(),
    };

    hub.hears(end(End::Remove, to_lose_authz()));
    hub.hears(work_read(1));
    hub.hears(Input::Saved {
        id: END,
        saved: Ok(()),
    });
    hub.hears(Input::Vacated {
        id: END,
        vacated: Ok(()),
    });
    hub.hears(Input::WorktreesRemoved {
        id: END,
        left: None,
        failed: vec![error.clone()],
    });
    let left = hub.hears(Input::Saved {
        id: END,
        saved: Ok(()),
    });
    let kept = hub.of_project(&name("kp")).cloned().collect::<Vec<_>>();
    hub.hears(end(End::Remove, to_lose_authz()));
    let again = hub.hears(work_read(1));

    assert_eq!(
        left,
        [ended(Err(EndWorkspaceError::WorktreeLeft {
            workspace: at("kp/0.19/authz"),
            error: Box::new(error),
            left: vec![AUTHZ.into()],
        }))]
    );
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].parts().metadata.deletion_timestamp, Some(now()));
    assert_eq!(
        again,
        [Output::Save {
            id: END,
            workspace: changed(kept[0].clone(), |it| it.unfinished =
                Some(Unfinished::Ending {
                    if_work_is_lost: IfWorkIsLost::LoseIt,
                })),
        }]
    );
}

#[test]
fn a_clone_and_a_workspace_that_is_not_there_are_not_removed() {
    let (mut hub, _) = hub_of_authz(WorktreeKind::Clone);

    let clone = hub.hears(end(End::Remove, to_lose_authz()));
    hub.hears(loaded("docs", KeptWorkspaces::default()));
    let nowhere = hub.hears(Input::Asked {
        id: END,
        asked_by: AskedBy::Me,
        request: Request::End {
            workspace: at("docs/main"),
            how: End::Archive,
            consent: to_lose_authz(),
            caller: None,
        },
    });

    assert_eq!(
        clone,
        [ended(Err(EndWorkspaceError::IsClone {
            workspace: at("kp/0.19/authz"),
            path: AUTHZ.into(),
        }))]
    );
    assert_eq!(
        nowhere,
        [ended(Err(EndWorkspaceError::NoWorkspace {
            workspace: at("docs/main"),
        }))]
    );
}

#[test]
fn an_answer_that_nothing_waits_for_changes_nothing() {
    let (mut hub, _) = hub_of_authz(WorktreeKind::Linked);
    hub.hears(end(End::Remove, Consent::default()));
    let before = hub.clone();

    let early = hub.hears(Input::Forgotten {
        id: END,
        forgotten: Ok(()),
    });

    assert_eq!(early, []);
    assert_eq!(hub, before);
}

#[test]
fn a_workspace_of_several_repositories_has_a_worktree_for_each_in_its_directory() {
    let one = workspace("kp/fix-links", "fix-links", "fix/links");
    let links = changed(one, |it| {
        it.layout = Layout::HoldsWorktrees;
        it.repositories.push(WorkspaceRepository {
            repository: "github.com/acme/docs".parse().expect("a repository"),
            branches: vec![],
            base: None,
        });
    });

    assert_eq!(
        links.worktrees(Path::new("/git/kp")),
        [
            PathBuf::from("/git/kp/fix-links/platform"),
            PathBuf::from("/git/kp/fix-links/docs"),
        ]
    );
}

#[test]
fn a_worktree_that_no_search_found_is_looked_for_before_it_is_adopted_or_refused() {
    let mut hub = hub(KeptWorkspaces::default(), vec![]);
    let by_hand = vec![worktree("/git/kp/by-hand", "by-hand")];

    let looks = hub.hears(adopt(1, "/git/kp/by-hand", None));
    // The search that runs may have passed the directory of this one.
    let waits = hub.hears(adopt(2, "/git/kp/nowhere", None));
    let again = hub.hears(found(vec![]));
    let adopts = hub.hears(found(by_hand));
    hub.hears(Input::Saved {
        id: RequestId::new(1),
        saved: Ok(()),
    });
    let refuses = hub.hears(Input::Enrolled {
        id: RequestId::new(1),
        enrolled: Ok(()),
    });

    assert_eq!(looks, [search("/git/kp")]);
    assert_eq!(waits, []);
    assert_eq!(again, [search("/git/kp")]);
    assert_eq!(
        adopts,
        [Output::Save {
            id: RequestId::new(1),
            workspace: workspace("kp/by-hand", "by-hand", "by-hand"),
        }]
    );
    assert_eq!(
        refuses.last(),
        Some(&Output::Answer {
            id: RequestId::new(2),
            answer: Answer::Adopted(Err(AdoptError::NoWorktree {
                path: "/git/kp/nowhere".into()
            })),
        })
    );
}

#[test]
fn a_search_that_is_due_finds_what_i_made_by_hand_and_never_runs_twice_at_once() {
    let mut hub = hub(KeptWorkspaces::default(), vec![]);

    let due = hub.hears(Input::SearchDue);
    let while_it_runs = hub.hears(Input::SearchDue);
    let nothing_new = hub.handle(found(vec![]), now());
    let due_again = hub.hears(Input::SearchDue);
    hub.hears(found(vec![worktree("/git/kp/by-hand", "by-hand")]));

    assert_eq!(due, [search("/git/kp")]);
    assert_eq!(while_it_runs, []);
    assert_eq!(nothing_new, [], "not even the tree is stated");
    assert_eq!(due_again, [search("/git/kp")]);
    assert_eq!(
        discovered(&hub),
        [("/git/kp/by-hand".into(), Some("kp/by-hand".into()))]
    );
}

#[test]
fn a_search_that_is_asked_for_while_one_runs_is_done_after_it_and_once() {
    let mut hub = hub(KeptWorkspaces::default(), vec![]);
    hub.hears(Input::SearchDue);

    let while_it_runs = [Input::SearchNow, Input::SearchNow].map(|input| hub.hears(input));
    let passed_already = hub.handle(found(vec![]), now());
    hub.hears(found(vec![worktree("/git/kp/by-hand", "by-hand")]));

    assert_eq!(while_it_runs, [[], []]);
    assert_eq!(passed_already, [search("/git/kp")]);
    assert_eq!(
        discovered(&hub),
        [("/git/kp/by-hand".into(), Some("kp/by-hand".into()))]
    );
    assert_eq!(hub.hears(Input::SearchNow), [search("/git/kp")]);
}

#[test]
fn a_directory_that_is_slow_holds_up_no_other_project() {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    let gmq = "/git/gmq/main";

    let asked_for = hub.hears(stated(&[
        ("gmq", "/git/gmq"),
        ("kp", "/git/kp"),
        ("kp-docs", "/git/kp/docs"),
    ]));
    hub.hears(loaded("gmq", KeptWorkspaces::default()));
    let slow = hub.hears(adopt(1, "/git/kp/main", None));
    hub.hears(found_in("/git/gmq", vec![worktree(gmq, "main")]));
    let due = hub.hears(Input::SearchDue);
    let goes_on = hub.hears(adopt(2, gmq, None));

    let of_both = Output::Search {
        directory: "/git/kp".into(),
        projects: vec!["/git/kp".into(), "/git/kp/docs".into()],
    };
    assert_eq!(asked_for[3..], [search("/git/gmq"), of_both]);
    assert_eq!(slow, []);
    assert_eq!(due, [search("/git/gmq")]);
    assert!(
        matches!(goes_on.as_slice(), [Output::Save { .. }]),
        "{goes_on:?}"
    );
}

#[test]
fn a_hub_with_no_project_searches_nothing_and_one_that_lost_its_project_answers_who_waited() {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    let none = hub.hears(stated(&[]));
    let due = hub.hears(Input::SearchDue);

    hub.hears(stated(&[("kp", "/git/kp")]));
    hub.hears(adopt(1, "/git/kp/main", None));
    let gone = hub.hears(stated(&[]));

    assert_eq!(none, []);
    assert_eq!(due, []);
    assert_eq!(
        gone,
        [Output::Answer {
            id: RequestId::new(1),
            answer: Answer::Adopted(Err(AdoptError::NoProject {
                path: "/git/kp/main".into()
            })),
        }]
    );
}

#[test]
fn what_is_left_in_a_project_is_each_workspace_that_is_not_archived() {
    let kp = name("kp");
    let archived = changed(workspace("kp/old", "old", "old"), |it| {
        it.archived_at = Some(now())
    });
    let half_archived = changed(workspace("kp/going", "going", "going"), |it| {
        it.archived_at = Some(now());
        it.unfinished = Some(Unfinished::Ending {
            if_work_is_lost: IfWorkIsLost::Refuse,
        });
    });
    let of = |workspaces| KeptWorkspaces {
        workspaces,
        ..KeptWorkspaces::default()
    };
    let in_use = workspace("kp/0.19/authz", "0.19/authz", "authz");

    let some = hub(of(vec![archived.clone(), half_archived, in_use]), vec![]);
    let none = hub(of(vec![archived]), vec![]);

    assert_eq!(
        some.left_in(&kp),
        Ok([at("kp/0.19/authz"), at("kp/going")].into())
    );
    assert_eq!(none.left_in(&kp), Ok(BTreeSet::new()));
}

#[test]
fn what_is_left_is_not_known_before_it_was_read_and_while_a_workspace_is_being_made() {
    let kp = name("kp");
    let not_loaded = Err(LeftInError::NotLoaded {
        project: kp.clone(),
    });
    let lost = WorkspaceStoreError {
        reason: "the disk is broken".into(),
    };

    let mut reading = Workspaces::new(laptop(), BranchNaming::default());
    let before = reading.left_in(&kp);
    reading.hears(stated(&[("kp", "/git/kp")]));
    let while_reading = reading.left_in(&kp);
    reading.hears(Input::Loaded {
        project: kp.clone(),
        loaded: Err(lost.clone()),
    });
    let unread = reading.left_in(&kp);
    let mut adopting = hub(
        KeptWorkspaces::default(),
        vec![worktree("/git/kp/fix-inbox", "fix-inbox")],
    );
    adopting.hears(adopt(1, "/git/kp/fix-inbox", None));

    assert_eq!(before, not_loaded);
    assert_eq!(while_reading, not_loaded);
    assert_eq!(
        unread,
        Err(LeftInError::Unavailable {
            project: kp.clone(),
            error: lost,
        })
    );
    assert_eq!(
        adopting.left_in(&kp),
        Err(LeftInError::BeingMade { project: kp })
    );
}

fn rename(address: &str, title: &str) -> Input {
    Input::Asked {
        id: RequestId::new(1),
        asked_by: AskedBy::Me,
        request: Request::Rename {
            workspace: at(address),
            title: title.into(),
        },
    }
}

fn renamed(outputs: &[Output]) -> &Result<Workspace, RenameWorkspaceError> {
    match outputs {
        [
            Output::Answer {
                answer: Answer::Renamed(renamed),
                ..
            },
        ] => renamed,
        other => panic!("no answer to a rename: {other:?}"),
    }
}

fn keeping_authz() -> KeptWorkspaces {
    KeptWorkspaces {
        workspaces: vec![workspace("kp/authz", "authz", "feat/authz")],
        ..KeptWorkspaces::default()
    }
}

#[test]
fn a_renamed_workspace_has_another_title_once_that_was_kept_and_nothing_else_changes() {
    let mut hub = hub(
        keeping_authz(),
        vec![worktree("/git/kp/authz", "feat/authz")],
    );
    let id = RequestId::new(1);
    let before = workspace("kp/authz", "authz", "feat/authz");
    let after = changed(before.clone(), |it| {
        it.title = WorkspaceTitle::new("Roles for everyone").expect("a title")
    });

    let saving = hub.hears(rename("kp/authz", " Roles  for\neveryone "));
    let error = WorkspaceStoreError {
        reason: "the disk is full".into(),
    };
    let not_kept = hub.hears(Input::Saved {
        id,
        saved: Err(error.clone()),
    });
    let still: Vec<_> = hub.of_project(&name("kp")).cloned().collect();
    hub.hears(rename("kp/authz", "Roles for everyone"));
    let kept = hub.hears(Input::Saved { id, saved: Ok(()) });

    assert_eq!(
        saving,
        [Output::Save {
            id,
            workspace: after.clone()
        }]
    );
    assert_eq!(
        *renamed(&not_kept),
        Err(RenameWorkspaceError::NotKept {
            workspace: at("kp/authz"),
            error
        })
    );
    assert_eq!(still, [before]);
    assert_eq!(*renamed(&kept), Ok(after.clone()));
    assert_eq!(hub.of_project(&name("kp")).collect::<Vec<_>>(), [&after]);
}

#[test]
fn a_title_that_says_nothing_or_too_much_is_refused_and_so_is_an_unknown_workspace() {
    let mut hub = hub(
        keeping_authz(),
        vec![worktree("/git/kp/authz", "feat/authz")],
    );
    let longest = "é".repeat(60);
    let too_long = "é".repeat(61);

    let mut refused = |address: &str, title: &str| {
        let outputs = hub.hears(rename(address, title));
        renamed(&outputs).clone().expect_err("refused")
    };
    let no_title = |error| RenameWorkspaceError::InvalidTitle { error };

    assert_eq!(
        refused("kp/authz", " \n "),
        no_title(WorkspaceTitleError::Empty)
    );
    assert_eq!(
        refused("kp/authz", &too_long),
        no_title(WorkspaceTitleError::TooLong {
            length: 61,
            longest: 60
        })
    );
    for title in ["\u{1b}[31mRoles", "Roles\u{7}"] {
        assert_eq!(
            refused("kp/authz", title),
            no_title(WorkspaceTitleError::ControlCharacter {
                title: title.to_owned()
            })
        );
    }
    for unknown in ["kp/gone", "other/authz"] {
        assert_eq!(
            refused(unknown, "Roles"),
            RenameWorkspaceError::NoWorkspace {
                workspace: at(unknown)
            }
        );
    }
    assert!(matches!(
        hub.hears(rename("kp/authz", &longest)).as_slice(),
        [Output::Save { .. }]
    ));
}

#[test]
fn a_clone_that_is_being_renamed_holds_the_removal_of_its_project_back() {
    let main = FoundWorktree {
        kind: WorktreeKind::Clone,
        ..worktree("/git/kp/main", "main")
    };
    let kept = KeptWorkspaces {
        workspaces: vec![workspace("kp/main", "main", "main")],
        ..KeptWorkspaces::default()
    };
    let mut hub = hub(kept, vec![main]);
    let id = RequestId::new(1);

    hub.hears(rename("kp/main", "The platform"));
    let while_saving = hub.left_in(&name("kp"));
    hub.hears(Input::Saved { id, saved: Ok(()) });

    assert_eq!(
        while_saving,
        Err(LeftInError::BeingMade {
            project: name("kp")
        })
    );
    assert_eq!(hub.left_in(&name("kp")), Ok(BTreeSet::new()));
}
