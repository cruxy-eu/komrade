//! The tree that the workspaces of a hub state, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{AskedBy, ProjectName, Repository, WorkspaceAddress};
use komrade_workspaces::{
    AdoptError, AgentIs, Answer, BranchNaming, CloneInProject, Consent, Contents, End,
    EndWorkspaceError, FoundBareClone, FoundCheckouts, FoundWorktree, HubProject, Input,
    KeptWorkspaces, MayEnd, Occupant, Output, OutsideWorktree, Premises, ProjectStatus,
    ProjectUnavailable, RemoveWorktreeError, Request, RequestId, Tree, TreeKnown, TreeSearch,
    Unfinished, UnreadableWorkspace, VacateError, WorkAt, WorkToLose, Workspace,
    WorkspaceRepository, WorkspaceStoreError, Workspaces, WorkspacesEvent, WorktreeKind,
};
use komrade_workspaces_conformance::{a_workspace, changed};

const AUTHZ: &str = "/git/kp/0.19/authz";
const ID: RequestId = RequestId::new(1);

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_900_000_000, 0).expect("a moment")
}

fn worktree(path: &str, branch: &str) -> FoundWorktree {
    FoundWorktree {
        path: path.into(),
        origin: Some("git@github.com:acme/platform.git".parse().expect("a URL")),
        branch: Some(branch.parse().expect("a branch")),
        kind: WorktreeKind::Linked,
    }
}

/// The workspace `kp/0.19/authz`, whose worktree is at [`AUTHZ`].
fn authz() -> Workspace {
    let repository: Repository = "github.com/acme/platform".parse().expect("a repository");
    a_workspace("kp/0.19/authz", |it| {
        it.repositories = vec![WorkspaceRepository {
            repository,
            branches: vec!["authz".parse().expect("a branch")],
            base: None,
        }];
        it.placed_at = Some(now());
    })
}

/// `kp`, also called `platform`, at `/git/kp`.
fn project() -> HubProject {
    HubProject {
        codes: BTreeMap::new(),
        name: "kp".parse().expect("a project name"),
        aliases: BTreeSet::from(["platform".parse().expect("a project name")]),
        directory: Some("/git/kp".into()),
        repositories: BTreeSet::new(),
        default_repositories: BTreeSet::new(),
    }
}

fn kp() -> Input {
    Input::ProjectsStated {
        elsewhere: BTreeMap::new(),
        projects: vec![project()],
    }
}

fn loaded(workspaces: Vec<Workspace>) -> Input {
    Input::Loaded {
        project: "kp".parse().expect("a project name"),
        loaded: Ok(KeptWorkspaces {
            workspaces,
            retired: BTreeSet::new(),
            ..KeptWorkspaces::default()
        }),
    }
}

fn found(worktrees: Vec<FoundWorktree>) -> Input {
    Input::Found {
        directory: "/git/kp".into(),
        checkouts: FoundCheckouts {
            worktrees,
            ..FoundCheckouts::default()
        },
    }
}

fn hub() -> Workspaces {
    Workspaces::new(
        "laptop".parse().expect("a machine name"),
        BranchNaming::default(),
    )
}

/// The hub of `kp`, which keeps `workspaces`, on a machine that found `worktrees`.
fn hub_of(workspaces: Vec<Workspace>, worktrees: Vec<FoundWorktree>) -> Workspaces {
    let mut hub = hub();
    for input in [kp(), loaded(workspaces), found(worktrees)] {
        hub.handle(input, now());
    }
    hub
}

/// The tree that `outputs` state, which comes first.
fn stated(outputs: &[Output]) -> Option<(&Tree, DateTime<Utc>)> {
    match outputs.first() {
        Some(Output::Emit(WorkspacesEvent::TreeStated { tree, as_of })) => Some((tree, *as_of)),
        _ => None,
    }
}

fn end(workspace: &str, how: End, consent: Consent) -> Input {
    Input::Asked {
        id: ID,
        asked_by: AskedBy::Me,
        request: Request::End {
            workspace: workspace.parse().expect("an address"),
            how,
            consent,
            caller: None,
        },
    }
}

/// The consent to lose the work in the worktree at `path`.
fn to_lose(path: &str) -> Consent {
    Consent {
        lose_work: BTreeSet::from([path.into()]),
        ..Consent::default()
    }
}

/// `kp/0.19/authz` holds `uncommitted` files that are nowhere else.
fn work_read(uncommitted: usize) -> Input {
    let at_authz = WorkAt {
        path: AUTHZ.into(),
        is_there: true,
        repository: Some("github.com/acme/platform".parse().expect("a repository")),
        branch: Some("authz".parse().expect("a branch")),
        head: None,
        work: WorkToLose {
            uncommitted,
            unpushed: 0,
            only_tagged: 0,
        },
        nested: Vec::new(),
        worktrees: BTreeSet::new(),
    };
    Input::WorkRead {
        id: ID,
        work: vec![Ok(at_authz)],
    }
}

/// Nothing runs in the workspace.
fn nobody_there() -> Input {
    Input::OccupantsOfRead {
        id: ID,
        occupants: Ok(BTreeMap::new()),
    }
}

fn saved() -> Input {
    Input::Saved {
        id: ID,
        saved: Ok(()),
    }
}

fn vacated() -> Input {
    Input::Vacated {
        id: ID,
        vacated: Ok(()),
    }
}

/// The tree of a machine without a project and without a worktree, once that is known.
fn nothing_there() -> Tree {
    Tree {
        known: TreeKnown::All,
        ..Tree::default()
    }
}

/// What is in the folder `0.19` of `kp`.
fn in_0_19(tree: &Tree) -> &Contents {
    &tree.projects[0].contents.folders[0].contents
}

#[test]
fn everything_in_a_project_is_in_the_folder_that_its_directories_are() {
    let hub = hub_of(
        vec![authz()],
        vec![
            worktree("/git/notes", "main"),
            worktree(AUTHZ, "other"),
            worktree("/git/kp/日本/main", "a"),
            worktree("/git/kp/0.19/104-control", "b"),
            worktree("/git/kp/main", "main"),
        ],
    );

    let tree = hub.tree();

    let paths = |contents: &Contents| {
        contents
            .discovered
            .iter()
            .map(|it| it.worktree.path.display().to_string())
            .collect::<Vec<_>>()
    };
    let kp = &tree.projects[0];
    assert_eq!(tree.projects.len(), 1);
    assert_eq!(kp.status, ProjectStatus::Ready);
    assert_eq!(
        paths(&kp.contents),
        ["/git/kp/main", "/git/kp/日本/main"],
        "a directory that gives no name is no folder"
    );
    assert_eq!(kp.contents.folders.len(), 1);
    assert_eq!(paths(in_0_19(&tree)), ["/git/kp/0.19/104-control"]);
    let [listed] = in_0_19(&tree).workspaces.as_slice() else {
        panic!("not one workspace: {tree:?}");
    };
    assert_eq!(listed.workspace, authz());
    assert_eq!(listed.directory.as_deref(), Some(Path::new(AUTHZ)));
    assert_eq!(listed.worktrees, [worktree(AUTHZ, "other")]);
    assert_eq!(
        tree.outside,
        [OutsideWorktree {
            worktree: worktree("/git/notes", "main"),
            configured_project: None,
        }]
    );
}

#[test]
fn a_project_says_when_what_is_listed_is_everything() {
    let status = |hub: &Workspaces| hub.tree().projects[0].status.clone();
    let mut hub = hub();
    let error = WorkspaceStoreError {
        reason: "the disk is gone".into(),
    };

    hub.handle(kp(), now());
    let loading = status(&hub);
    let mut lost = hub.clone();
    hub.handle(loaded(vec![authz()]), now());
    let unsearched = status(&hub);
    let early = hub.handle(end("kp/0.19/authz", End::Remove, Consent::default()), now());
    hub.handle(found(vec![]), now());
    lost.handle(
        Input::Loaded {
            project: "kp".parse().expect("a project name"),
            loaded: Err(error.clone()),
        },
        now(),
    );

    assert_eq!(loading, ProjectStatus::Reading);
    assert_eq!(unsearched, ProjectStatus::Reading);
    assert!(
        matches!(
            early.as_slice(),
            [Output::Answer {
                answer: Answer::Ended(Err(_)),
                ..
            }]
        ),
        "{early:?}"
    );
    assert_eq!(status(&hub), ProjectStatus::Ready);
    assert_eq!(
        status(&lost),
        ProjectStatus::Unavailable {
            error: ProjectUnavailable::NotKept { error }
        }
    );
}

/// A search of `/git/kp` that found `worktrees`, and could not read `unreadable`.
fn searched(worktrees: Vec<FoundWorktree>, unreadable: &str) -> Input {
    Input::Found {
        directory: "/git/kp".into(),
        checkouts: FoundCheckouts {
            worktrees,
            unreadable: BTreeMap::from([(unreadable.into(), "Device not configured".into())]),
            ..FoundCheckouts::default()
        },
    }
}

#[test]
fn a_project_whose_directory_cannot_be_read_is_unavailable_and_keeps_what_was_known() {
    let mut hub = hub_of(vec![authz()], vec![worktree(AUTHZ, "authz")]);

    hub.handle(searched(vec![], "/git/kp"), now());
    let missing = hub.tree();
    let refused = hub.handle(end("kp/0.19/authz", End::Remove, to_lose(AUTHZ)), now());
    hub.handle(found(vec![]), now());
    let back = hub.tree();

    let error = ProjectUnavailable::NotSearched {
        path: "/git/kp".into(),
        reason: "Device not configured".into(),
    };
    assert_eq!(
        missing.projects[0].status,
        ProjectStatus::Unavailable {
            error: error.clone()
        }
    );
    assert_eq!(
        in_0_19(&missing).workspaces[0].worktrees,
        [worktree(AUTHZ, "authz")]
    );
    assert_eq!(
        refused,
        [Output::Answer {
            id: ID,
            answer: Answer::Ended(Err(EndWorkspaceError::Unavailable {
                project: "kp".parse().expect("a project name"),
                error,
            })),
        }]
    );
    assert_eq!(back.projects[0].status, ProjectStatus::Ready);
    assert_eq!(in_0_19(&back).workspaces[0].worktrees, []);
}

#[test]
fn what_is_below_a_directory_that_cannot_be_read_stays_known_and_the_rest_is_renewed() {
    let mut hub = hub_of(
        vec![authz()],
        vec![worktree(AUTHZ, "authz"), worktree("/git/kp/old", "old")],
    );

    hub.handle(
        searched(vec![worktree("/git/kp/new", "new")], "/git/kp/0.19"),
        now(),
    );

    let tree = hub.tree();
    let kp = &tree.projects[0];
    assert_eq!(kp.status, ProjectStatus::Ready);
    assert_eq!(
        in_0_19(&tree).workspaces[0].worktrees,
        [worktree(AUTHZ, "authz")]
    );
    let paths: Vec<_> = kp
        .contents
        .discovered
        .iter()
        .map(|it| it.worktree.path.as_path())
        .collect();
    assert_eq!(paths, [Path::new("/git/kp/new")]);
}

#[test]
fn the_first_tree_has_every_project_that_the_daemon_starts_with() {
    let docs = HubProject {
        codes: BTreeMap::new(),
        name: "docs".parse().expect("a project name"),
        aliases: BTreeSet::new(),
        ..project()
    };
    let projects = vec![project(), docs];

    let outputs = hub().handle(
        Input::ProjectsStated {
            projects,
            elsewhere: BTreeMap::new(),
        },
        now(),
    );
    let with_none = hub().handle(
        Input::ProjectsStated {
            projects: vec![],
            elsewhere: BTreeMap::new(),
        },
        now(),
    );

    let (tree, _) = stated(&outputs).expect("stated");
    let names: Vec<_> = tree.projects.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["docs", "kp"]);
    assert!(
        matches!(
            outputs[1..],
            [
                Output::Load { .. },
                Output::Load { .. },
                Output::Search { .. }
            ]
        ),
        "{outputs:?}"
    );
    assert_eq!(stated(&with_none), Some((&nothing_there(), now())));
}

#[test]
fn the_tree_is_stated_whole_when_it_is_another_one_and_each_time_with_a_later_moment() {
    let mut hub = hub();
    let later = now() + TimeDelta::seconds(5);

    let first = hub.handle(found(vec![]), now());
    let same = hub.handle(found(vec![]), later);
    hub.handle(kp(), later);
    // The clock was set back.
    let missed = hub.handle(loaded(vec![authz()]), now());
    let last = hub.handle(found(vec![worktree(AUTHZ, "authz")]), now());
    let missed_at = stated(&missed).expect("stated").1;

    assert_eq!(stated(&first), Some((&nothing_there(), now())));
    assert_eq!(same, []);
    assert!(missed_at > later, "{missed_at}");
    let (tree, as_of) = stated(&last).expect("stated");
    assert!(as_of > missed_at, "{as_of}");
    assert_eq!(
        tree,
        &hub.tree(),
        "whoever missed the others has everything"
    );
    assert_eq!(in_0_19(tree).workspaces[0].workspace, authz());
}

#[test]
fn a_workspace_says_why_it_is_not_finished_until_it_is_tried_again() {
    let mut hub = hub_of(vec![authz()], vec![worktree(AUTHZ, "authz")]);
    let left = RemoveWorktreeError::NotRemoved {
        path: AUTHZ.into(),
        reason: "it is locked".into(),
    };
    let reason = |hub: &Workspaces| in_0_19(&hub.tree()).workspaces[0].not_finished.clone();
    let ask = || end("kp/0.19/authz", End::Remove, to_lose(AUTHZ));

    hub.handle(ask(), now());
    hub.handle(work_read(1), now());
    hub.handle(nobody_there(), now());
    hub.handle(saved(), now());
    let while_removing = reason(&hub);
    hub.handle(vacated(), now());
    let failed = vec![left];
    hub.handle(
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
        now(),
    );
    // That the work may be lost is withdrawn, and then it is answered.
    let answered = hub.handle(saved(), now());
    let failed = reason(&hub);
    hub.handle(ask(), now());
    hub.handle(work_read(1), now());
    hub.handle(nobody_there(), now());
    hub.handle(saved(), now());
    let tried_again = reason(&hub);

    assert_eq!(while_removing, None);
    assert!(stated(&answered).is_some(), "{answered:?}");
    assert!(
        failed
            .as_ref()
            .is_some_and(|it| it.contains("it is locked")),
        "{failed:?}"
    );
    assert_eq!(tried_again, None);
}

#[test]
fn an_end_that_an_agent_holds_back_is_stated_while_it_is_tried_and_that_the_workspace_stays_after_it()
 {
    let claude = Occupant {
        id: "claude".into(),
        name: "claude".into(),
    };
    for how in [End::Archive, End::Remove] {
        let mut hub = hub_of(vec![authz()], vec![worktree(AUTHZ, "authz")]);
        let before = hub.tree();
        hub.handle(end("kp/0.19/authz", how, Consent::default()), now());
        hub.handle(work_read(0), now());
        let there = Input::OccupantsOfRead {
            id: ID,
            occupants: Ok([(claude.clone(), AgentIs::NotWorking)].into()),
        };
        hub.handle(there, now());
        let vacating = hub.handle(saved(), now());
        let held_back = Input::Vacated {
            id: ID,
            vacated: Err(VacateError::HeldBack {
                working: [claude.clone()].into(),
            }),
        };
        hub.handle(held_back, now());
        let answered = hub.handle(saved(), now());

        let (tried, _) = stated(&vacating).expect("stated");
        assert!(in_0_19(tried).workspaces[0].workspace.is_ending());
        let (stays, _) = stated(&answered).expect("stated");
        assert_eq!(*stays, before);
        assert!(
            matches!(
                answered.last(),
                Some(Output::Answer {
                    answer: Answer::Ended(Err(EndWorkspaceError::ConsentNeeded { .. })),
                    ..
                })
            ),
            "{answered:?}"
        );
    }
}

#[test]
fn a_refusal_that_began_nothing_leaves_no_reason() {
    let mut hub = hub_of(
        vec![authz()],
        vec![FoundWorktree {
            kind: WorktreeKind::Clone,
            ..worktree(AUTHZ, "authz")
        }],
    );

    let refused = hub.handle(end("kp/0.19/authz", End::Remove, Consent::default()), now());

    assert!(
        matches!(
            refused.as_slice(),
            [Output::Answer {
                answer: Answer::Ended(Err(_)),
                ..
            }]
        ),
        "{refused:?}"
    );
    assert_eq!(in_0_19(&hub.tree()).workspaces[0].not_finished, None);
}

#[test]
fn a_worktree_at_the_place_of_an_archived_workspace_is_somebodys() {
    let archived = changed(authz(), |it| it.archived_at = Some(now()));
    let again = worktree(AUTHZ, "again");
    let mut hub = hub_of(vec![archived.clone()], vec![again.clone()]);

    let tree = hub.tree();
    let adopted = hub.handle(
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request: Request::Adopt {
                path: AUTHZ.into(),
                name: None,
            },
        },
        now(),
    );
    let removing = [
        end("kp/0.19/authz", End::Remove, to_lose(AUTHZ)),
        Input::WorkRead {
            id: ID,
            work: vec![],
        },
        nobody_there(),
        saved(),
        vacated(),
    ]
    .map(|input| hub.handle(input, now()));

    let contents = in_0_19(&tree);
    assert_eq!(contents.workspaces[0].workspace, archived);
    assert_eq!(contents.workspaces[0].worktrees, []);
    assert_eq!(contents.discovered[0].worktree, again);
    assert_eq!(
        adopted,
        [Output::Answer {
            id: ID,
            answer: Answer::Adopted(Err(AdoptError::NameTaken {
                workspace: archived.parts().address.clone(),
            })),
        }]
    );
    let [reading, _, saving, vacating, removing] = removing;
    assert!(
        matches!(reading.as_slice(), [Output::ReadWork { worktrees, .. }] if worktrees.is_empty()),
        "{reading:?}"
    );
    let [Output::Save { workspace, .. }] = saving.as_slice() else {
        panic!("not kept: {saving:?}");
    };
    assert_eq!(workspace.parts().unfinished, None);
    let vacates = Output::Vacate {
        id: ID,
        workspace: archived.into_parts().address,
        premises: Premises::default(),
        may_end: MayEnd::UnlessItWorks {
            agreed: BTreeSet::new(),
        },
        caller: None,
        asked_by: AskedBy::Me,
    };
    assert!(vacating.contains(&vacates), "{vacating:?}");
    let removes_nothing = removing.iter().any(|output| {
        matches!(output, Output::RemoveWorktrees { worktrees, .. } if worktrees.is_empty())
    });
    assert!(removes_nothing, "{removing:?}");
}

#[test]
fn an_alias_of_a_project_finds_it_in_a_request() {
    let making = changed(authz(), |it| it.unfinished = Some(Unfinished::Making));
    let mut hub = hub_of(vec![making], vec![worktree(AUTHZ, "authz")]);
    let workspace: WorkspaceAddress = "platform/0.19/authz".parse().expect("an address");

    let finishing = hub.handle(
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request: Request::Finish { workspace },
        },
        now(),
    );

    assert_eq!(
        finishing,
        [Output::Save {
            id: ID,
            workspace: authz(),
        }]
    );
}

#[test]
fn the_clones_of_a_project_are_told_once_it_was_searched_and_not_while_its_disk_is_away() {
    let main = FoundWorktree {
        kind: WorktreeKind::Clone,
        ..worktree("/git/kp/main", "main")
    };
    let bare = FoundBareClone {
        path: "/git/kp/docs.git".into(),
        origin: Some("git@github.com:acme/docs.git".parse().expect("a URL")),
    };
    let checkouts = |checkouts| Input::Found {
        directory: "/git/kp".into(),
        checkouts,
    };
    let both = FoundCheckouts {
        worktrees: vec![main.clone()],
        bare_clones: vec![bare],
        ..FoundCheckouts::default()
    };
    let away = FoundCheckouts {
        unreadable: BTreeMap::from([("/git/kp".into(), "it is not there".into())]),
        ..FoundCheckouts::default()
    };
    let emptied = FoundCheckouts {
        empty: BTreeSet::from(["/git/kp".into()]),
        ..FoundCheckouts::default()
    };
    let told = |clones: &[(&str, &str)]| {
        let clones = clones.iter().map(|(path, repository)| CloneInProject {
            path: path.into(),
            repository: repository.parse().expect("a repository"),
        });
        BTreeMap::from([("kp".parse().expect("a project name"), clones.collect())])
    };
    let main_alone = [("/git/kp/main", "github.com/acme/platform")];

    let mut hub = hub();
    hub.handle(kp(), now());
    hub.handle(loaded(vec![]), now());
    assert_eq!(hub.tree().clones, BTreeMap::new());
    hub.handle(checkouts(both), now());
    assert_eq!(
        hub.tree().clones,
        told(&[("/git/kp/docs.git", "github.com/acme/docs"), main_alone[0]])
    );
    hub.handle(found(vec![main.clone()]), now());
    assert_eq!(hub.tree().clones, told(&main_alone));
    for nothing in [away, emptied] {
        hub.handle(checkouts(nothing), now());
        assert_eq!(hub.tree().clones, BTreeMap::new());
        hub.handle(found(vec![main.clone()]), now());
        assert_eq!(hub.tree().clones, told(&main_alone));
    }
}

#[test]
fn a_tree_does_not_know_everything_until_a_search_and_a_load_that_did_not_fail() {
    let emptied = || Input::Found {
        directory: "/git/kp".into(),
        checkouts: FoundCheckouts {
            empty: BTreeSet::from(["/git/kp".into()]),
            ..FoundCheckouts::default()
        },
    };
    let not_loaded = || Input::Loaded {
        project: "kp".parse().expect("a project name"),
        loaded: Err(WorkspaceStoreError {
            reason: "the disk is busy".into(),
        }),
    };
    let there = || found(vec![worktree(AUTHZ, "authz")]);
    let kept = || loaded(vec![authz()]);
    for (what, first, then) in [
        ("not read", [kept(), searched(vec![], "/git/kp")], there()),
        ("emptied", [kept(), emptied()], there()),
        ("not loaded", [not_loaded(), there()], kept()),
    ] {
        let mut hub = hub();
        hub.handle(kp(), now());
        assert_eq!(hub.tree().known, TreeKnown::NotAll, "{what}: at first");

        for input in first {
            hub.handle(input, now());
        }
        let failed = hub.tree();
        hub.handle(Input::LookedAt, now());
        let looks_again = hub.tree();
        hub.handle(then, now());
        let succeeded = hub.tree();
        hub.handle(searched(vec![], "/git/kp"), now());
        let failed_later = hub.tree();

        assert_eq!(failed.search, TreeSearch::Done, "{what}: it is over");
        assert_eq!(
            failed.known,
            TreeKnown::WhatCouldBeRead,
            "{what}: it failed"
        );
        assert_eq!(
            looks_again.known,
            TreeKnown::WhatCouldBeRead,
            "{what}: once more"
        );
        assert_eq!(succeeded.known, TreeKnown::All, "{what}: it did not fail");
        let stays = "what was known stays";
        assert_eq!(failed_later.known, TreeKnown::All, "{what}: {stays}");
    }
}

#[test]
fn a_project_with_another_directory_is_not_known_until_that_one_was_read() {
    let mut hub = hub_of(vec![], vec![worktree(AUTHZ, "authz")]);
    assert_eq!(hub.tree().known, TreeKnown::All);

    let moved = Input::ProjectsStated {
        projects: vec![HubProject {
            directory: Some("/mnt/kp".into()),
            ..project()
        }],
        elsewhere: BTreeMap::new(),
    };
    hub.handle(moved, now());
    let away = Input::Found {
        directory: "/mnt/kp".into(),
        checkouts: FoundCheckouts {
            unreadable: BTreeMap::from([("/mnt/kp".into(), "it is not there".into())]),
            ..FoundCheckouts::default()
        },
    };
    assert_eq!(hub.tree().known, TreeKnown::NotAll);
    hub.handle(away, now());

    assert_eq!(hub.tree().known, TreeKnown::WhatCouldBeRead);
}

#[test]
fn a_project_whose_records_could_not_be_read_is_read_again_with_the_next_look() {
    let project = || "kp".parse::<ProjectName>().expect("a project name");
    let loads = |outputs: &[Output]| {
        let loads = outputs
            .iter()
            .filter(|it| matches!(it, Output::Load { .. }));
        loads.count()
    };
    let error = WorkspaceStoreError {
        reason: "the disk is busy".into(),
    };
    let failed = || Input::Loaded {
        project: project(),
        loaded: Err(error.clone()),
    };
    let lost = ProjectStatus::Unavailable {
        error: ProjectUnavailable::NotKept {
            error: error.clone(),
        },
    };
    let mut hub = hub();
    hub.handle(kp(), now());
    hub.handle(found(vec![worktree(AUTHZ, "authz")]), now());
    assert_eq!(loads(&hub.handle(failed(), now())), 0, "not at once");

    for look in [Input::SearchDue, Input::LookedAt, Input::SearchNow] {
        assert_eq!(loads(&hub.handle(look, now())), 1);
        let meanwhile = hub.handle(Input::SearchDue, now());
        assert_eq!(loads(&meanwhile), 0, "one at a time");
        assert_eq!(hub.tree().projects[0].status, lost);
        let refused = hub.handle(end("kp/0.19/authz", End::Remove, to_lose(AUTHZ)), now());
        assert!(
            matches!(
                refused.as_slice(),
                [Output::Answer {
                    answer: Answer::Ended(Err(_)),
                    ..
                }]
            ),
            "{refused:?}"
        );
        hub.handle(failed(), now());
    }

    hub.handle(Input::SearchDue, now());
    let damaged = UnreadableWorkspace {
        address: "kp/login".parse().expect("an address"),
        directory: None,
        reason: "it is no JSON".into(),
    };
    let kept = KeptWorkspaces {
        workspaces: vec![authz()],
        unreadable: vec![damaged],
        ..KeptWorkspaces::default()
    };
    let read = Input::Loaded {
        project: project(),
        loaded: Ok(kept),
    };
    hub.handle(read, now());

    let tree = hub.tree();
    let [kp] = tree.projects.as_slice() else {
        panic!("not one project: {tree:?}");
    };
    assert_ne!(kp.status, lost);
    assert_eq!(kp.contents.unreadable.len(), 1, "it is still damaged");
    assert_eq!(kp.contents.folders[0].contents.workspaces.len(), 1);
    assert_eq!(loads(&hub.handle(Input::SearchDue, now())), 0);
}

/// The repositories of the clones that `hub` tells of the project `called`, by path. None when it says nothing of it.
fn clones_told(hub: &Workspaces, called: &str) -> Option<Vec<String>> {
    let clones = hub.tree().clones;
    let told = clones.get(&called.parse().expect("a project name"))?;
    let paths = told.iter().map(|it| it.path.display().to_string());
    Some(paths.collect())
}

#[test]
fn a_clone_that_git_cannot_read_for_once_stays_and_a_worktree_whose_clone_is_gone_does_not() {
    let clone = FoundWorktree {
        kind: WorktreeKind::Clone,
        ..worktree("/git/kp/main", "main")
    };
    let bare = FoundBareClone {
        path: "/git/kp/docs.git".into(),
        origin: Some("git@github.com:acme/docs.git".parse().expect("a URL")),
    };
    let mut hub = hub();
    hub.handle(kp(), now());
    hub.handle(loaded(vec![]), now());
    let mut finds = |worktrees: Vec<FoundWorktree>, bare_clones, broken: &[&str]| {
        let broken = broken.iter().map(|path| (path.into(), "no config".into()));
        let checkouts = FoundCheckouts {
            worktrees,
            bare_clones,
            broken: broken.collect(),
            ..FoundCheckouts::default()
        };
        let directory = "/git/kp".into();
        hub.handle(
            Input::Found {
                directory,
                checkouts,
            },
            now(),
        );
        clones_told(&hub, "kp").expect("it was searched")
    };

    let linked = worktree("/git/kp/fix", "fix");
    finds(vec![clone.clone(), linked], vec![bare], &[]);
    let all = ["/git/kp/docs.git", "/git/kp/fix", "/git/kp/main"];
    let unread = finds(vec![], vec![], &all);
    let read_again = finds(vec![clone], vec![], &["/git/kp/docs.git"]);
    let gone = finds(vec![], vec![], &[]);

    assert_eq!(unread, ["/git/kp/docs.git", "/git/kp/main"]);
    assert_eq!(read_again, ["/git/kp/docs.git", "/git/kp/main"]);
    assert_eq!(gone, Vec::<String>::new());
}

#[test]
fn a_project_inside_another_waits_for_a_search_that_began_after_it_was_declared() {
    let docs = HubProject {
        name: "docs".parse().expect("a project name"),
        aliases: BTreeSet::new(),
        directory: Some("/git/kp/docs".into()),
        ..project()
    };
    let search = Output::Search {
        directory: "/git/kp".into(),
        projects: vec!["/git/kp".into(), "/git/kp/docs".into()],
    };
    let mut hub = hub();
    hub.handle(kp(), now());

    let both = Input::ProjectsStated {
        elsewhere: BTreeMap::new(),
        projects: vec![project(), docs],
    };
    hub.handle(both, now());
    // This one does not know that the directory of `docs` is to be looked at, and says nothing of it.
    let outdated = hub.handle(found(vec![]), now());

    assert_eq!(clones_told(&hub, "docs"), None);
    assert!(outdated.contains(&search), "{outdated:?}");
    hub.handle(found(vec![]), now());
    assert_eq!(clones_told(&hub, "docs"), Some(vec![]));
}
