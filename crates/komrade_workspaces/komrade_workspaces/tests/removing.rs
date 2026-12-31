//! Removing what is no workspace, and what is no record that can be read, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, AskedBy, MachineName, ProjectName, SessionId, WorkspaceAddress};
use komrade_workspaces::{
    AdoptError, Answer, BranchNaming, CloneToRemove, Consent, End, EndOccupantsError,
    EndWorkspaceError, FilesLeft, FindOutsideError, ForgetWorkspaceError, ForgottenClone,
    FoundCheckouts, FoundWorktree, HeadAt, HeldBack, HubProject, IfWorkIsLost, InConfiguredProject,
    Input, KeptWorkspaces, LeftInError, MergedAt, Nested, NestedNotKnown, Occupant, Output,
    OutsideWorktree, Placement, ReadOccupantsError, ReadWorktreeError, RemoveCheckoutError,
    RemoveWorktreeError, Removed, Request, RequestId, TreeKnown, TreeSearch, UnreadableWorkspace,
    WhatToRemove, WorkAt, WorkToLose, Workspace, WorkspaceDir, WorkspaceRepository,
    WorkspaceStoreError, Workspaces, WorkspacesEvent, WorktreeKind, WorktreeToRemove,
};
use komrade_workspaces_conformance::a_workspace;

const ID: RequestId = RequestId::new(1);

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_900_000_000, 0).expect("a moment")
}

fn hears(hub: &mut Workspaces, input: Input) -> Vec<Output> {
    let mut outputs = hub.handle(input, now());
    outputs.retain(|output| !matches!(output, Output::Emit(WorkspacesEvent::TreeStated { .. })));
    outputs
}

fn kp() -> ProjectName {
    ProjectName::new("kp").expect("a project name")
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

fn found(path: &str, kind: WorktreeKind) -> FoundWorktree {
    FoundWorktree {
        path: path.into(),
        origin: Some("git@github.com:acme/platform.git".parse().expect("a URL")),
        branch: Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().parse().expect("a branch")),
        kind,
    }
}

fn workspace(address: &str) -> Workspace {
    a_workspace(address, |it| {
        it.placement = Placement::Machine { machine: laptop() };
        it.repositories = vec![WorkspaceRepository {
            repository: "github.com/acme/platform".parse().expect("a repository"),
            branches: vec![it.title.as_str().parse().expect("a branch")],
            base: None,
        }];
        it.placed_at = Some(now());
    })
}

fn keeps(workspaces: Vec<Workspace>) -> KeptWorkspaces {
    KeptWorkspaces {
        workspaces,
        ..KeptWorkspaces::default()
    }
}

fn stated() -> Input {
    stated_at("/git/kp")
}

/// The project `kp` with its directory at `directory`.
fn stated_at(directory: &str) -> Input {
    Input::ProjectsStated {
        elsewhere: BTreeMap::new(),
        projects: vec![HubProject {
            codes: BTreeMap::new(),
            name: kp(),
            aliases: BTreeSet::new(),
            directory: Some(directory.into()),
            repositories: BTreeSet::new(),
            default_repositories: BTreeSet::new(),
        }],
    }
}

/// The hub of `kp`, at `/git/kp`, which keeps `kept`, on a machine with the clone `main` and its worktree `authz`.
fn hub(kept: KeptWorkspaces) -> Workspaces {
    hub_that_finds(kept, search_found())
}

fn hub_that_finds(kept: KeptWorkspaces, found: Input) -> Workspaces {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    hears(&mut hub, stated());
    hears(
        &mut hub,
        Input::Loaded {
            project: kp(),
            loaded: Ok(kept),
        },
    );
    hears(&mut hub, found);
    hub
}

fn search_found() -> Input {
    Input::Found {
        directory: "/git/kp".into(),
        checkouts: FoundCheckouts {
            worktrees: vec![
                found("/git/kp/authz", WorktreeKind::Linked),
                found("/git/kp/main", WorktreeKind::Clone),
            ],
            ..FoundCheckouts::default()
        },
    }
}

fn remove(path: &str, what: WhatToRemove, lose_work: &[&str]) -> Input {
    remove_ending(path, what, lose_work, &[])
}

fn remove_ending(path: &str, what: WhatToRemove, lose_work: &[&str], end: &[&str]) -> Input {
    Input::Asked {
        id: ID,
        asked_by: AskedBy::Me,
        request: Request::Remove {
            path: path.into(),
            what,
            lose_work: lose_work.iter().map(PathBuf::from).collect(),
            end: end.iter().copied().map(SessionId::from).collect(),
        },
    }
}

fn work_at(path: &str, uncommitted: usize) -> WorkAt {
    WorkAt {
        path: path.into(),
        is_there: true,
        repository: Some("github.com/acme/platform".parse().expect("a repository")),
        branch: Some("authz".parse().expect("a branch")),
        head: None,
        work: WorkToLose {
            uncommitted,
            ..WorkToLose::default()
        },
        nested: Vec::new(),
        worktrees: BTreeSet::new(),
    }
}

fn nobody() -> Input {
    Input::OccupantsRead {
        id: ID,
        occupants: Ok(BTreeSet::new()),
    }
}

/// Hands `read` in, and says of each path that is asked about then that no symbolic link is in it.
fn looks(hub: &mut Workspaces, read: Input) -> Vec<Output> {
    looks_through(hub, read, &[])
}

/// The same, where each of `links` leads from its first path to its second.
fn looks_through(hub: &mut Workspaces, read: Input, links: &[(&str, &str)]) -> Vec<Output> {
    let outputs = hears(hub, read);
    let [Output::Resolve { id, paths }] = outputs.as_slice() else {
        return outputs;
    };
    let real = |path: &PathBuf| {
        let mut links = links.iter();
        let through = links.find_map(|(link, to)| {
            let below = path.strip_prefix(link).ok()?;
            Some(Path::new(to).join(below).components().collect())
        });
        through.unwrap_or_else(|| path.clone())
    };
    let resolved = paths.iter().map(|path| (path.clone(), real(path)));
    let resolved = resolved.collect();
    hears(hub, Input::PathsResolved { id: *id, resolved })
}

fn answered(outputs: &[Output]) -> &Answer {
    let answers = outputs.iter().find_map(|output| match output {
        Output::Answer { answer, .. } => Some(answer),
        _ => None,
    });
    answers.unwrap_or_else(|| panic!("no answer: {outputs:?}"))
}

fn refused(outputs: &[Output]) -> &RemoveCheckoutError {
    match answered(outputs) {
        Answer::Removed(Err(error)) => error,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_discovered_worktree_goes_once_nothing_would_be_lost_and_nothing_runs_there() {
    let mut hub = hub(KeptWorkspaces::default());

    let reads = hears(
        &mut hub,
        remove("/git/kp/authz", WhatToRemove::Worktree, &[]),
    );
    let checks = looks(
        &mut hub,
        Input::WorkRead {
            id: ID,
            work: vec![Ok(work_at("/git/kp/authz", 0))],
        },
    );
    let removes = hears(&mut hub, nobody());
    let done = hears(
        &mut hub,
        Input::WorktreesRemoved {
            id: ID,
            left: None,
            failed: vec![],
        },
    );

    assert_eq!(
        reads,
        [Output::ReadWork {
            id: ID,
            worktrees: vec!["/git/kp/authz".into()],
            within: "/git/kp".into(),
            places: BTreeMap::new(),
        }]
    );
    assert_eq!(
        checks,
        [Output::ReadOccupants {
            id: ID,
            directory: "/git/kp/authz".into(),
        }]
    );
    assert_eq!(
        removes,
        [Output::RemoveWorktrees {
            id: ID,
            worktrees: vec![WorktreeToRemove {
                path: "/git/kp/authz".into(),
                if_work_is_lost: IfWorkIsLost::Refuse,
                named: BTreeSet::new(),
                merged_at: None,
            }],
            within: "/git/kp".into(),
            directory_above: None,
        }]
    );
    assert_eq!(
        done,
        [
            Output::Emit(WorkspacesEvent::CheckoutRemoved {
                path: "/git/kp/authz".into(),
            }),
            Output::Answer {
                id: ID,
                answer: Answer::Removed(Ok(Removed {
                    path: "/git/kp/authz".into(),
                    merged: None,
                    left: None,
                })),
            },
        ]
    );
    let left: Vec<_> = hub.discovered().map(|it| it.worktree.path).collect();
    assert_eq!(left, [PathBuf::from("/git/kp/main")]);
}

#[test]
fn commits_that_were_merged_hold_a_discovered_worktree_back_no_more() {
    let mut hub = hub(KeptWorkspaces::default());
    let mut work = work_at("/git/kp/authz", 0);
    work.work.unpushed = 2;
    work.head = Some(HeadAt {
        commit: "c0ffee".into(),
        unpushed: 2,
    });

    hears(
        &mut hub,
        remove("/git/kp/authz", WhatToRemove::Worktree, &[]),
    );
    let asks = looks(
        &mut hub,
        Input::WorkRead {
            id: ID,
            work: vec![Ok(work)],
        },
    );
    hears(
        &mut hub,
        Input::MergedTold {
            id: ID,
            merged: BTreeMap::from([(
                "/git/kp/authz".into(),
                MergedAt::Merged { pull_request: 12 },
            )]),
        },
    );
    let removes = hears(&mut hub, nobody());
    let done = hears(
        &mut hub,
        Input::WorktreesRemoved {
            id: ID,
            left: None,
            failed: vec![],
        },
    );

    assert!(matches!(asks.as_slice(), [Output::AskMerged { .. }]));
    let [Output::RemoveWorktrees { worktrees, .. }] = removes.as_slice() else {
        panic!("it is not removed: {removes:?}");
    };
    assert_eq!(worktrees[0].merged_at.as_deref(), Some("c0ffee"));
    let Answer::Removed(Ok(removed)) = answered(&done) else {
        panic!("it was not removed: {done:?}");
    };
    assert_eq!(removed.merged, Some(12));
}

#[test]
fn a_whole_clone_goes_only_with_everything_named_that_goes_with_it() {
    let nested = || Nested {
        path: "/git/kp/main/target/other".into(),
        work: Ok(WorkToLose::default()),
    };
    let read = || Input::CloneRead {
        id: ID,
        read: Ok(WorkAt {
            nested: vec![nested()],
            worktrees: ["/git/kp/authz".into()].into(),
            ..work_at("/git/kp/main", 1)
        }),
    };
    let named = ["/git/kp/main", "/git/kp/main/target/other", "/git/kp/authz"];

    for left_out in 0..named.len() {
        let mut hub = hub(KeptWorkspaces::default());
        let mut some = named.to_vec();
        some.remove(left_out);
        hears(&mut hub, remove("/git/kp/main", WhatToRemove::Clone, &some));
        let outputs = looks(&mut hub, read());
        let RemoveCheckoutError::ConsentNeeded { to_give_up, .. } = refused(&outputs) else {
            panic!("refused for something else: {outputs:?}");
        };
        assert_eq!(to_give_up.work.len(), 1);
        assert_eq!(to_give_up.nested, [nested()]);
        assert_eq!(to_give_up.worktrees, ["/git/kp/authz".into()].into());
    }

    let mut hub = hub(KeptWorkspaces::default());
    let reads = hears(
        &mut hub,
        remove("/git/kp/main", WhatToRemove::Clone, &named),
    );
    looks(&mut hub, read());
    let removes = hears(&mut hub, nobody());
    let done = hears(
        &mut hub,
        Input::CloneRemoved {
            id: ID,
            removed: Ok(None),
        },
    );

    assert_eq!(
        reads,
        [Output::ReadClone {
            id: ID,
            path: "/git/kp/main".into(),
            within: "/git/kp".into(),
            places: BTreeMap::new(),
        }]
    );
    assert_eq!(
        removes,
        [Output::RemoveClone {
            id: ID,
            clone: CloneToRemove {
                path: "/git/kp/main".into(),
                if_work_is_lost: IfWorkIsLost::LoseIt,
                named: named[1..].iter().map(PathBuf::from).collect(),
            },
            within: "/git/kp".into(),
        }]
    );
    assert!(matches!(answered(&done), Answer::Removed(Ok(_))));
    assert!(
        matches!(done.last(), Some(Output::Search { .. })),
        "its worktree elsewhere is another one now: {done:?}"
    );
}

#[test]
fn what_is_asked_for_has_to_be_what_is_there() {
    let mut hub = hub(keeps(vec![workspace("kp/authz")]));

    let clone = hears(
        &mut hub,
        remove("/git/kp/main", WhatToRemove::Worktree, &["/git/kp/main"]),
    );
    let adopted = hears(
        &mut hub,
        remove("/git/kp/authz", WhatToRemove::Worktree, &[]),
    );
    let outside = hears(&mut hub, remove("/home/notes", WhatToRemove::Worktree, &[]));
    hears(&mut hub, remove("/git/kp/gone", WhatToRemove::Clone, &[]));
    let unknown = hears(&mut hub, search_found());

    assert_eq!(
        *refused(&clone),
        RemoveCheckoutError::IsClone {
            path: "/git/kp/main".into()
        }
    );
    assert_eq!(
        *refused(&adopted),
        RemoveCheckoutError::IsWorkspace {
            path: "/git/kp/authz".into(),
            workspace: at("kp/authz"),
        }
    );
    assert_eq!(
        *refused(&outside),
        RemoveCheckoutError::NoProject {
            path: "/home/notes".into()
        }
    );
    assert_eq!(
        *refused(&unknown),
        RemoveCheckoutError::NoWorktree {
            path: "/git/kp/gone".into()
        }
    );
}

#[test]
fn a_clone_whose_worktree_is_a_workspace_stays_whatever_is_agreed_to() {
    let mut hub = hub(keeps(vec![workspace("kp/authz")]));

    let everything = ["/git/kp/main", "/git/kp/authz"];
    hears(
        &mut hub,
        remove("/git/kp/main", WhatToRemove::Clone, &everything),
    );
    let outputs = looks(
        &mut hub,
        Input::CloneRead {
            id: ID,
            read: Ok(WorkAt {
                worktrees: ["/git/kp/authz".into()].into(),
                ..work_at("/git/kp/main", 0)
            }),
        },
    );

    assert_eq!(
        *refused(&outputs),
        RemoveCheckoutError::HoldsWorkspace {
            path: "/git/kp/main".into(),
            workspace: at("kp/authz"),
        }
    );
}

#[test]
fn a_worktree_stays_while_something_runs_there_or_it_cannot_be_removed() {
    let mut hub = hub(KeptWorkspaces::default());
    let mut up_to_the_check = |occupants: &[&str]| {
        hears(
            &mut hub,
            remove("/git/kp/authz", WhatToRemove::Worktree, &["/git/kp/authz"]),
        );
        looks(
            &mut hub,
            Input::WorkRead {
                id: ID,
                work: vec![Ok(work_at("/git/kp/authz", 1))],
            },
        );
        let occupants = Ok(occupants.iter().map(|id| occupant(id)).collect());
        hears(&mut hub, Input::OccupantsRead { id: ID, occupants })
    };

    let occupied = up_to_the_check(&["claude"]);
    up_to_the_check(&[]);
    let locked = hears(
        &mut hub,
        Input::WorktreesRemoved {
            id: ID,
            left: None,
            failed: vec![RemoveWorktreeError::NotRemoved {
                path: "/git/kp/authz".into(),
                reason: "somebody locked it".into(),
            }],
        },
    );

    assert_eq!(
        *refused(&occupied),
        RemoveCheckoutError::Occupied {
            path: "/git/kp/authz".into(),
            occupants: [occupant("claude")].into(),
        }
    );
    assert_eq!(
        *refused(&locked),
        RemoveCheckoutError::NotRemoved {
            path: "/git/kp/authz".into(),
            reason: "somebody locked it".into(),
            ended: BTreeSet::new(),
            files: FilesLeft::All,
        }
    );
    assert_eq!(hub.discovered().count(), 2);
}

fn occupant(id: &str) -> Occupant {
    Occupant {
        id: id.into(),
        name: id.into(),
    }
}

#[test]
fn what_runs_there_ends_after_every_check_and_only_when_each_is_named() {
    let read = || Input::WorkRead {
        id: ID,
        work: vec![Ok(work_at("/git/kp/authz", 1))],
    };
    let occupants = |of: &[&str]| Input::OccupantsRead {
        id: ID,
        occupants: Ok(of.iter().map(|id| occupant(id)).collect()),
    };
    let ask = |lose_work: &[&str]| {
        remove_ending(
            "/git/kp/authz",
            WhatToRemove::Worktree,
            lose_work,
            &["claude"],
        )
    };
    let mut hub = hub(KeptWorkspaces::default());

    hears(&mut hub, ask(&[]));
    let work_would_be_lost = looks(&mut hub, read());
    hears(&mut hub, ask(&["/git/kp/authz"]));
    looks(&mut hub, read());
    let not_named = hears(&mut hub, occupants(&["claude", "docs"]));
    hears(&mut hub, ask(&["/git/kp/authz"]));
    looks(&mut hub, read());
    let ends = hears(&mut hub, occupants(&["claude"]));
    let ended = Err(EndOccupantsError {
        reason: "tmux does not answer".into(),
    });
    let recounts = hears(&mut hub, Input::OccupantsEnded { id: ID, ended });
    let goes_on = hears(&mut hub, occupants(&["claude"]));
    hears(&mut hub, ask(&["/git/kp/authz"]));
    looks(&mut hub, read());
    hears(&mut hub, occupants(&["claude"]));
    let removes = hears(
        &mut hub,
        Input::OccupantsEnded {
            id: ID,
            ended: Ok(()),
        },
    );

    assert!(matches!(
        refused(&work_would_be_lost),
        RemoveCheckoutError::ConsentNeeded { .. }
    ));
    assert_eq!(
        *refused(&not_named),
        RemoveCheckoutError::Occupied {
            path: "/git/kp/authz".into(),
            occupants: [occupant("claude"), occupant("docs")].into(),
        }
    );
    assert_eq!(
        ends,
        [Output::EndOccupants {
            id: ID,
            directory: "/git/kp/authz".into(),
            named: ["claude".into()].into(),
            asked_by: AskedBy::Me,
        }]
    );
    assert_eq!(
        *refused(&goes_on),
        RemoveCheckoutError::NotRemoved {
            path: "/git/kp/authz".into(),
            reason: "tmux does not answer".into(),
            ended: BTreeSet::new(),
            files: FilesLeft::All,
        }
    );
    assert!(matches!(
        recounts.as_slice(),
        [Output::ReadOccupants { .. }]
    ));
    assert!(matches!(
        removes.as_slice(),
        [Output::RemoveWorktrees { .. }]
    ));
}

#[test]
fn a_removal_that_fails_says_which_sessions_ended_and_whether_files_went() {
    let occupants = |of: &[&str]| Ok(of.iter().map(|id| occupant(id)).collect::<BTreeSet<_>>());
    let ends = || {
        let mut hub = hub(KeptWorkspaces::default());
        let authz = "/git/kp/authz";
        let ask = remove_ending(authz, WhatToRemove::Worktree, &[], &["claude", "docs"]);
        hears(&mut hub, ask);
        looks(
            &mut hub,
            Input::WorkRead {
                id: ID,
                work: vec![Ok(work_at(authz, 0))],
            },
        );
        let occupants = occupants(&["claude", "docs"]);
        hears(&mut hub, Input::OccupantsRead { id: ID, occupants });
        hub
    };
    let one_stays = |occupants: Result<BTreeSet<Occupant>, ReadOccupantsError>| {
        let mut hub = ends();
        let ended = Err(EndOccupantsError {
            reason: "`docs` did not end".into(),
        });
        hears(&mut hub, Input::OccupantsEnded { id: ID, ended });
        hears(&mut hub, Input::OccupantsRead { id: ID, occupants })
    };
    let all_ended = |error: RemoveWorktreeError| {
        let mut hub = ends();
        let ended = Ok(());
        hears(&mut hub, Input::OccupantsEnded { id: ID, ended });
        let failed = vec![error];
        hears(
            &mut hub,
            Input::WorktreesRemoved {
                id: ID,
                failed,
                left: None,
            },
        )
    };
    let authz = || PathBuf::from("/git/kp/authz");
    let not_removed = |reason: &str, ended: &[&str], files| RemoveCheckoutError::NotRemoved {
        path: authz(),
        reason: reason.into(),
        ended: ended.iter().map(|id| occupant(id)).collect(),
        files,
    };

    assert_eq!(
        *refused(&one_stays(occupants(&["docs"]))),
        not_removed("`docs` did not end", &["claude"], FilesLeft::All)
    );
    let not_known = one_stays(Err(ReadOccupantsError {
        reason: "tmux does not answer".into(),
    }));
    assert!(
        refused(&not_known)
            .to_string()
            .contains("what ended by then is not known"),
        "{not_known:?}"
    );
    let reason = || "Permission denied".to_owned();
    assert_eq!(
        *refused(&all_ended(RemoveWorktreeError::HalfRemoved {
            path: authz(),
            reason: reason(),
        })),
        not_removed(&reason(), &["claude", "docs"], FilesLeft::MaybeNotAll)
    );
    let nothing_there = all_ended(RemoveWorktreeError::NothingFound {
        path: authz(),
        reason: "its disk may be missing".into(),
    });
    assert!(
        matches!(
            refused(&nothing_there),
            RemoveCheckoutError::NotRemoved { ended, .. } if ended.len() == 2
        ),
        "{nothing_there:?}"
    );
}

#[test]
fn a_clone_that_cannot_be_read_holds_its_worktrees_all_the_same() {
    let read = || Input::CloneRead {
        id: ID,
        read: Err(ReadWorktreeError::NotRead {
            path: "/git/kp/main".into(),
            reason: "bad object HEAD".into(),
            nested: vec![],
            worktrees: ["/git/kp/authz".into()].into(),
        }),
    };
    let ask = |lose_work: &[&str]| remove("/git/kp/main", WhatToRemove::Clone, lose_work);

    let mut adopted = hub(keeps(vec![workspace("kp/authz")]));
    hears(&mut adopted, ask(&["/git/kp/main", "/git/kp/authz"]));
    let holds_one = looks(&mut adopted, read());
    let mut discovered = hub(KeptWorkspaces::default());
    hears(&mut discovered, ask(&["/git/kp/main"]));
    let not_named = looks(&mut discovered, read());

    assert_eq!(
        *refused(&holds_one),
        RemoveCheckoutError::HoldsWorkspace {
            path: "/git/kp/main".into(),
            workspace: at("kp/authz"),
        }
    );
    let RemoveCheckoutError::ConsentNeeded { to_give_up, .. } = refused(&not_named) else {
        panic!("refused for something else: {not_named:?}");
    };
    assert_eq!(to_give_up.not_read[0].reason, "bad object HEAD");
    assert_eq!(to_give_up.worktrees, ["/git/kp/authz".into()].into());
}

#[test]
fn a_worktree_goes_only_when_those_that_lose_their_clone_with_it_are_named_and_no_workspace() {
    let path = "/git/kp/authz";
    let read = || Input::WorkRead {
        id: ID,
        work: vec![Ok(WorkAt {
            worktrees: ["/git/kp/lib-fix".into()].into(),
            ..work_at(path, 0)
        })],
    };
    let ask = |lose_work: &[&str]| remove(path, WhatToRemove::Worktree, lose_work);

    let mut adopted = hub(keeps(vec![workspace("kp/lib-fix")]));
    hears(&mut adopted, ask(&["/git/kp/lib-fix"]));
    let holds_one = looks(&mut adopted, read());
    let mut hub = hub(KeptWorkspaces::default());
    hears(&mut hub, ask(&[path]));
    let not_named = looks(&mut hub, read());
    hears(&mut hub, ask(&["/git/kp/lib-fix"]));
    looks(&mut hub, read());
    let removes = hears(&mut hub, nobody());

    assert_eq!(
        *refused(&holds_one),
        RemoveCheckoutError::HoldsWorkspace {
            path: path.into(),
            workspace: at("kp/lib-fix"),
        }
    );
    let RemoveCheckoutError::ConsentNeeded { to_give_up, .. } = refused(&not_named) else {
        panic!("refused for something else: {not_named:?}");
    };
    assert_eq!(to_give_up.worktrees, ["/git/kp/lib-fix".into()].into());
    let [Output::RemoveWorktrees { worktrees, .. }] = removes.as_slice() else {
        panic!("it is not removed: {removes:?}");
    };
    assert_eq!(worktrees[0].named, ["/git/kp/lib-fix".into()].into());
}

/// The projects `kp`, at `/git/kp`, and `docs`, at `/work`.
fn two_projects() -> Input {
    let Input::ProjectsStated { mut projects, .. } = stated() else {
        unreachable!("it states them");
    };
    projects.push(HubProject {
        codes: BTreeMap::new(),
        name: docs(),
        directory: Some("/work".into()),
        ..projects[0].clone()
    });
    Input::ProjectsStated {
        projects,
        elsewhere: BTreeMap::new(),
    }
}

fn docs() -> ProjectName {
    ProjectName::new("docs").expect("a project name")
}

#[test]
fn nothing_is_removed_while_the_workspaces_of_another_project_are_not_known() {
    let mut hub = hub(KeptWorkspaces::default());
    let ask = || remove("/git/kp/authz", WhatToRemove::Worktree, &[]);
    let read = || Input::WorkRead {
        id: ID,
        work: vec![Ok(work_at("/git/kp/authz", 0))],
    };

    hears(&mut hub, ask());
    hears(&mut hub, two_projects());
    let came_meanwhile = looks(&mut hub, read());
    let loading = hears(&mut hub, ask());
    let error = WorkspaceStoreError {
        reason: "the disk failed".into(),
    };
    let loaded = Input::Loaded {
        project: docs(),
        loaded: Err(error),
    };
    hears(&mut hub, loaded);
    let unavailable = hears(&mut hub, ask());

    let not_loaded = RemoveCheckoutError::NotLoaded { project: docs() };
    assert_eq!(*refused(&came_meanwhile), not_loaded);
    assert_eq!(*refused(&loading), not_loaded);
    assert!(
        matches!(
            refused(&unavailable),
            RemoveCheckoutError::Unavailable { project, .. } if *project == docs()
        ),
        "{unavailable:?}"
    );
}

#[test]
fn a_project_that_is_declared_after_the_look_stops_a_removal_until_the_first_file_goes() {
    let declares = |hub: &mut Workspaces| {
        hears(hub, two_projects());
        let loaded = Ok(KeptWorkspaces::default());
        let project = docs();
        hears(hub, Input::Loaded { project, loaded });
    };
    let shell = || Occupant {
        id: "shell".into(),
        name: "zsh".into(),
    };
    let asked = || {
        let mut hub = hub(KeptWorkspaces::default());
        let ask = remove_ending("/git/kp/authz", WhatToRemove::Worktree, &[], &["shell"]);
        hears(&mut hub, ask);
        hub
    };
    let read = |hub: &mut Workspaces| {
        let work = vec![Ok(work_at("/git/kp/authz", 0))];
        looks(hub, Input::WorkRead { id: ID, work })
    };
    let is_refused = |outputs: &[Output]| {
        let error = refused(outputs).to_string();
        assert!(error.contains("the project `docs`"), "{error}");
    };

    let mut while_it_is_read = asked();
    declares(&mut while_it_is_read);
    read(&mut while_it_is_read);
    is_refused(&hears(&mut while_it_is_read, nobody()));

    let mut while_a_session_ends = asked();
    read(&mut while_a_session_ends);
    let occupants = Ok([shell()].into());
    hears(
        &mut while_a_session_ends,
        Input::OccupantsRead { id: ID, occupants },
    );
    declares(&mut while_a_session_ends);
    let ended = Input::OccupantsEnded {
        id: ID,
        ended: Ok(()),
    };
    let outputs = hears(&mut while_a_session_ends, ended);
    is_refused(&outputs);
    let RemoveCheckoutError::NotRemoved { ended, .. } = refused(&outputs) else {
        panic!("it says what ended: {outputs:?}");
    };
    assert_eq!(*ended, [shell()].into());
}

#[test]
fn a_workspace_is_known_by_where_it_really_is() {
    let of_docs = || {
        let mut hub = hub(KeptWorkspaces::default());
        hears(&mut hub, two_projects());
        let loaded = Ok(keeps(vec![workspace("docs/authz")]));
        let project = docs();
        hears(&mut hub, Input::Loaded { project, loaded });
        hub
    };
    let read = |worktree: &str| Input::CloneRead {
        id: ID,
        read: Ok(WorkAt {
            worktrees: [worktree.into()].into(),
            ..work_at("/git/kp/main", 0)
        }),
    };
    let removes = |worktree: &str, to: &str| {
        let mut hub = of_docs();
        let lose_work = [worktree];
        hears(
            &mut hub,
            remove("/git/kp/main", WhatToRemove::Clone, &lose_work),
        );
        looks_through(&mut hub, read(worktree), &[("/work", to)])
    };

    let elsewhere = removes("/disk/work/authz", "/disk/work");
    let in_it = removes("/disk/other", "/git/kp/main/work");
    let another = removes("/disk/other", "/disk/work");
    let mut itself = of_docs();
    hears(
        &mut itself,
        remove("/git/kp/authz", WhatToRemove::Worktree, &[]),
    );
    let work = vec![Ok(work_at("/git/kp/authz", 0))];
    let itself = looks_through(
        &mut itself,
        Input::WorkRead { id: ID, work },
        &[("/work", "/git/kp")],
    );

    assert_eq!(
        *refused(&elsewhere),
        RemoveCheckoutError::HoldsWorkspace {
            path: "/git/kp/main".into(),
            workspace: at("docs/authz"),
        }
    );
    assert!(
        matches!(
            refused(&in_it),
            RemoveCheckoutError::NotRemoved { reason, .. } if reason.contains("the project `docs`")
        ),
        "{in_it:?}"
    );
    assert!(matches!(another.as_slice(), [Output::ReadOccupants { .. }]));
    assert_eq!(
        *refused(&itself),
        RemoveCheckoutError::IsWorkspace {
            path: "/git/kp/authz".into(),
            workspace: at("docs/authz"),
        }
    );
}

fn broken(address: &str, directory: Option<&str>) -> KeptWorkspaces {
    KeptWorkspaces {
        unreadable: vec![UnreadableWorkspace {
            address: at(address),
            directory: directory.map(|it| WorkspaceDir::new(Path::new(it)).expect("a directory")),
            reason: "it is no document".into(),
        }],
        ..keeps(vec![workspace("kp/main")])
    }
}

#[test]
fn a_record_that_cannot_be_read_blocks_its_own_workspace_alone() {
    // Its directory is known in one, and follows from its name in the other.
    for kept in [broken("kp/authz", None), broken("kp/login", Some("authz"))] {
        let address = kept.unreadable[0].address.clone();
        let mut hub = hub(kept);

        let ended = hears(
            &mut hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request: Request::End {
                    workspace: address.clone(),
                    how: End::Remove,
                    consent: Consent::default(),
                    caller: None,
                },
            },
        );
        let adopted = hears(
            &mut hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request: Request::Adopt {
                    path: "/git/kp/authz".into(),
                    name: None,
                },
            },
        );
        let removed = hears(
            &mut hub,
            remove("/git/kp/authz", WhatToRemove::Worktree, &[]),
        );

        assert_eq!(
            *answered(&ended),
            Answer::Ended(Err(EndWorkspaceError::Unreadable {
                workspace: address.clone(),
                reason: "it is no document".into(),
            }))
        );
        assert_eq!(
            *answered(&adopted),
            Answer::Adopted(Err(AdoptError::Adopted {
                path: "/git/kp/authz".into(),
                workspace: address.clone(),
            }))
        );
        assert!(matches!(
            refused(&removed),
            RemoveCheckoutError::IsWorkspace { .. }
        ));
        assert_eq!(hub.discovered().count(), 0);
        assert_eq!(hub.of_project(&kp()).count(), 1);
        let tree = hub.tree();
        let listed = &tree.projects[0].contents.unreadable;
        assert_eq!(listed[0].address, address);
        assert_eq!(
            listed[0].directory.as_deref(),
            Some(Path::new("/git/kp/authz"))
        );
        assert_eq!(hub.left_in(&kp()), Ok([address].into()));
    }
}

#[test]
fn no_worktree_of_a_record_that_cannot_be_read_counts_as_left_over() {
    let both = ["/git/kp/authz/docs", "/git/kp/authz/platform"];
    let mut worktrees = vec![found("/git/kp/main", WorktreeKind::Clone)];
    worktrees.extend(both.map(|path| found(path, WorktreeKind::Linked)));
    let checkouts = FoundCheckouts {
        worktrees,
        ..FoundCheckouts::default()
    };
    let searched = Input::Found {
        directory: "/git/kp".into(),
        checkouts,
    };
    let mut hub = hub_that_finds(broken("kp/authz", Some("authz")), searched);

    assert_eq!(hub.discovered().count(), 0);
    for path in both {
        let removed = hears(&mut hub, remove(path, WhatToRemove::Worktree, &[]));
        let workspace = at("kp/authz");
        assert_eq!(
            *refused(&removed),
            RemoveCheckoutError::IsWorkspace {
                path: path.into(),
                workspace: workspace.clone(),
            }
        );
        // What removes a worktree without the workspaces asks this first.
        let held_back = HeldBack::IsWorkspace { workspace };
        assert_eq!(may_go(&hub, path, &[]), Err(held_back));
    }
}

#[test]
fn forgetting_drops_the_record_alone_and_its_name_stays_taken() {
    let mut hub = hub(broken("kp/authz", None));
    let forget = |address: &str| Input::Asked {
        id: ID,
        asked_by: AskedBy::Me,
        request: Request::Forget {
            workspace: at(address),
        },
    };

    let readable = hears(&mut hub, forget("kp/main"));
    let forgets = hears(&mut hub, forget("kp/authz"));
    let done = hears(
        &mut hub,
        Input::Forgotten {
            id: ID,
            forgotten: Ok(()),
        },
    );
    let again = hears(&mut hub, forget("kp/authz"));
    let adopted = hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request: Request::Adopt {
                path: "/git/kp/authz".into(),
                name: None,
            },
        },
    );

    assert_eq!(
        *answered(&readable),
        Answer::Forgotten(Err(ForgetWorkspaceError::Readable {
            workspace: at("kp/main")
        }))
    );
    assert_eq!(
        forgets,
        [Output::Forget {
            id: ID,
            workspace: at("kp/authz"),
        }]
    );
    assert_eq!(
        done,
        [Output::Answer {
            id: ID,
            answer: Answer::Forgotten(Ok(at("kp/authz"))),
        }],
        "no workspace was removed, so no session ends"
    );
    assert_eq!(
        *answered(&again),
        Answer::Forgotten(Err(ForgetWorkspaceError::NoWorkspace {
            workspace: at("kp/authz")
        }))
    );
    assert_eq!(
        *answered(&adopted),
        Answer::Adopted(Err(AdoptError::NameTaken {
            workspace: at("kp/authz")
        }))
    );
}

#[test]
fn an_adopted_clone_holds_its_project_back_only_until_it_is_found() {
    let mut reading = Workspaces::new(laptop(), BranchNaming::default());
    hears(&mut reading, stated());
    hears(
        &mut reading,
        Input::Loaded {
            project: kp(),
            loaded: Ok(keeps(vec![workspace("kp/main")])),
        },
    );
    let before_the_search = reading.left_in(&kp());
    hears(&mut reading, search_found());

    let with_a_worktree = hub(keeps(vec![workspace("kp/main"), workspace("kp/authz")]));

    assert_eq!(
        before_the_search,
        Err(LeftInError::NotLoaded { project: kp() })
    );
    assert_eq!(reading.left_in(&kp()), Ok(BTreeSet::new()));
    assert_eq!(with_a_worktree.left_in(&kp()), Ok([at("kp/authz")].into()));
}

#[test]
fn a_forgotten_clone_is_its_workspace_again_and_no_other_directory_is() {
    let long_ago = DateTime::from_timestamp(1_800_000_000, 0);
    let clone = || ForgottenClone {
        directory: "/git/kp/main".into(),
        placed_at: long_ago,
    };
    let forgotten = || KeptWorkspaces {
        retired: [at("kp/platform"), at("kp/old")].into(),
        forgotten: [(at("kp/platform"), clone())].into(),
        ..KeptWorkspaces::default()
    };
    let adopts = |path: &str, name: Option<&str>| {
        let request = Request::Adopt {
            path: path.into(),
            name: name.map(|name| name.parse().expect("a name")),
        };
        hears(
            &mut hub(forgotten()),
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request,
            },
        )
    };

    let proposed: Vec<_> = hub(forgotten())
        .discovered()
        .map(|it| it.proposed)
        .collect();
    let again = adopts("/git/kp/main", None);
    let by_name = adopts("/git/kp/main", Some("platform"));
    let another = adopts("/git/kp/authz", Some("platform"));
    let removed = adopts("/git/kp/main", Some("old"));

    assert_eq!(proposed, [Some(at("kp/authz")), Some(at("kp/platform"))]);
    for saves in [again, by_name] {
        let [Output::Save { workspace, .. }] = saves.as_slice() else {
            panic!("it is not adopted: {saves:?}");
        };
        assert_eq!(workspace.parts().address, at("kp/platform"));
        assert_eq!(workspace.parts().placed_at, long_ago, "it never went");
    }
    let renamed = adopts("/git/kp/main", Some("gizmos"));
    let [Output::Save { workspace, .. }] = renamed.as_slice() else {
        panic!("it is not adopted: {renamed:?}");
    };
    assert_eq!(
        workspace.parts().placed_at,
        Some(now()),
        "it is another one"
    );
    for (refused, workspace) in [(another, at("kp/platform")), (removed, at("kp/old"))] {
        assert_eq!(
            *answered(&refused),
            Answer::Adopted(Err(AdoptError::NameTaken { workspace }))
        );
    }
}

#[test]
fn the_clones_of_a_removed_project_are_forgotten_and_nothing_else_of_them_goes() {
    let main = workspace("kp/main");
    let clone = ForgottenClone {
        directory: "/git/kp/main".into(),
        placed_at: main.parts().placed_at,
    };
    let mut hub = hub(keeps(vec![main]));

    let drops = hears(&mut hub, Input::ProjectRemoved { project: kp() });
    let left: Vec<_> = hub.discovered().map(|it| it.worktree.path).collect();
    hears(
        &mut hub,
        Input::ProjectsStated {
            projects: vec![],
            elsewhere: BTreeMap::new(),
        },
    );
    let declared_again = hears(&mut hub, stated());
    let loads = hears(&mut hub, Input::Dropped { project: kp() });

    assert_eq!(
        drops,
        [Output::Drop {
            project: kp(),
            workspaces: [(at("kp/main"), clone)].into(),
        }]
    );
    assert!(left.contains(&"/git/kp/main".into()));
    assert!(
        !declared_again.contains(&Output::Load { project: kp() }),
        "the record may still be there: {declared_again:?}"
    );
    assert_eq!(loads, [Output::Load { project: kp() }]);
}

/// Whether `path` may go by itself with `others`, where no symbolic link leads anywhere.
fn may_go(hub: &Workspaces, path: &str, others: &[&str]) -> Result<(), HeldBack> {
    let nested = |path: &&str| Nested {
        path: path.into(),
        work: Ok(WorkToLose::default()),
    };
    may_go_with(hub, path, &others.iter().map(nested).collect::<Vec<_>>())
}

fn may_go_with(hub: &Workspaces, path: &str, nested: &[Nested]) -> Result<(), HeldBack> {
    let claimed = hub.claimed();
    let nested_at = nested.iter().map(|it| &it.path);
    let paths = claimed.paths().chain(nested_at).cloned();
    let resolved = paths
        .chain([path.into()])
        .map(|path| (path.clone(), path))
        .collect();
    claimed.may_go(Path::new(path), nested, &BTreeSet::new(), &resolved)
}

#[test]
fn a_worktree_goes_by_itself_unless_a_workspace_or_a_project_would_go_or_lose_its_clone() {
    let hub = hub(keeps(vec![workspace("kp/authz")]));
    let authz = || at("kp/authz");

    assert_eq!(may_go(&hub, "/git/kp/web", &[]), Ok(()));
    assert_eq!(may_go(&hub, "/git/elsewhere", &["/git/other"]), Ok(()));
    assert_eq!(
        may_go(&hub, "/git/kp/authz", &[]),
        Err(HeldBack::IsWorkspace { workspace: authz() })
    );
    assert_eq!(
        may_go(&hub, "/git/elsewhere", &["/git/kp/authz"]),
        Err(HeldBack::HoldsWorkspace { workspace: authz() })
    );
    assert_eq!(
        may_go(&hub, "/git", &["/git/kp/authz"]),
        Err(HeldBack::HoldsWorkspace { workspace: authz() })
    );
    let folder = Nested {
        path: "/git/kp/authz".into(),
        work: Err(NestedNotKnown::IsFolder { workspace: authz() }),
    };
    assert_eq!(may_go_with(&hub, "/git/kp/authz/..", &[folder]), Ok(()));
    assert_eq!(
        may_go(&hub, "/git", &[]),
        Err(HeldBack::HoldsProject { project: kp() })
    );
}

#[test]
fn while_the_workspaces_of_a_project_are_not_known_only_what_is_elsewhere_goes_by_itself() {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    hears(&mut hub, stated());

    assert_eq!(may_go(&hub, "/git/elsewhere", &[]), Ok(()));
    for (path, others) in [
        ("/git/kp/authz", &[][..]),
        ("/git/elsewhere", &["/git/kp/authz"][..]),
    ] {
        assert!(matches!(
            may_go(&hub, path, others),
            Err(HeldBack::NotKnown { project, .. }) if project == kp()
        ));
    }
    assert_eq!(
        may_go(&hub, "/git", &[]),
        Err(HeldBack::HoldsProject { project: kp() })
    );
}

/// `authz` of the repository `notes`, which is in the configured project `notes`, at `/git/notes`.
fn outside() -> OutsideWorktree {
    OutsideWorktree {
        worktree: found("/git/notes/authz", WorktreeKind::Linked),
        configured_project: Some(InConfiguredProject {
            name: "notes".into(),
            aliases: vec![],
            directory: "/git/notes".into(),
        }),
    }
}

/// The hub of [`hub`], which also looks for what is in no project, and found [`outside`] there.
fn hub_that_looks_outside() -> Workspaces {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default()).looking_outside();
    let started = hears(&mut hub, stated());
    assert!(started.contains(&Output::SearchOutside));
    let loaded = Ok(KeptWorkspaces::default());
    let project = kp();
    hears(&mut hub, Input::Loaded { project, loaded });
    hears(&mut hub, search_found());
    let found = Ok(vec![outside()]);
    hears(&mut hub, Input::OutsideFound { found });
    hub
}

#[test]
fn a_worktree_in_no_project_goes_after_the_same_checks_within_its_configured_project() {
    let mut hub = hub_that_looks_outside();
    let path = "/git/notes/authz";
    let asks = || remove(path, WhatToRemove::Worktree, &[]);
    let read = |uncommitted| Input::WorkRead {
        id: ID,
        work: vec![Ok(work_at(path, uncommitted))],
    };

    let reads = hears(&mut hub, asks());
    let would_lose = looks(&mut hub, read(1));
    hears(&mut hub, asks());
    looks(&mut hub, read(0));
    let removes = hears(&mut hub, nobody());
    let failed = vec![];
    let done = hears(
        &mut hub,
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
    );

    assert_eq!(
        reads,
        [Output::ReadWork {
            id: ID,
            worktrees: vec![path.into()],
            within: "/git/notes".into(),
            places: BTreeMap::new(),
        }]
    );
    assert!(matches!(
        refused(&would_lose),
        RemoveCheckoutError::ConsentNeeded { .. }
    ));
    assert!(matches!(
        removes.as_slice(),
        [Output::RemoveWorktrees { within, .. }] if within == Path::new("/git/notes")
    ));
    assert!(matches!(answered(&done[1..]), Answer::Removed(Ok(_))));
    assert_eq!(hub.outside().count(), 0);
}

#[test]
fn one_in_no_project_that_is_not_known_is_looked_for_once() {
    let mut hub = hub_that_looks_outside();
    let ask = || remove("/git/notes/new", WhatToRemove::Worktree, &[]);

    let looks_for_it = hears(&mut hub, ask());
    let new = OutsideWorktree {
        worktree: found("/git/notes/new", WorktreeKind::Linked),
        ..outside()
    };
    let found = Ok(vec![outside(), new]);
    let reads = hears(&mut hub, Input::OutsideFound { found });

    assert_eq!(looks_for_it, [Output::SearchOutside]);
    assert!(matches!(reads.as_slice(), [Output::ReadWork { .. }]));

    let mut hub = hub_that_looks_outside();
    hears(&mut hub, ask());
    let failed = FindOutsideError {
        reason: "the sessions could not be listed".into(),
    };
    let found = Err(failed);
    let not_there = hears(&mut hub, Input::OutsideFound { found });

    assert_eq!(
        *refused(&not_there),
        RemoveCheckoutError::NoProject {
            path: "/git/notes/new".into()
        }
    );
    assert_eq!(hub.outside().collect::<Vec<_>>(), [outside()], "as known");
}

/// The projects of [`stated`], and `notes` around [`outside`].
fn stated_with_notes() -> Input {
    let Input::ProjectsStated { mut projects, .. } = stated() else {
        panic!("not the projects");
    };
    projects.push(HubProject {
        codes: BTreeMap::new(),
        name: "notes".parse().expect("a project name"),
        directory: Some("/git/notes".into()),
        ..projects[0].clone()
    });
    Input::ProjectsStated {
        projects,
        elsewhere: BTreeMap::new(),
    }
}

#[test]
fn what_a_project_got_around_it_is_listed_in_none_until_that_one_lists_it() {
    let path = Path::new("/git/notes/authz");
    let is_in_none = |hub: &Workspaces| hub.outside().any(|it| it.worktree.path == path);
    let is_discovered = |hub: &Workspaces| hub.discovered().any(|it| it.worktree.path == path);
    let loads = || Input::Loaded {
        project: "notes".parse().expect("a project name"),
        loaded: Ok(KeptWorkspaces::default()),
    };
    let finds = || Input::Found {
        directory: "/git/notes".into(),
        checkouts: FoundCheckouts {
            worktrees: vec![outside().worktree],
            ..FoundCheckouts::default()
        },
    };
    for answers in [[loads(), finds()], [finds(), loads()]] {
        let mut hub = hub_that_looks_outside();

        hears(&mut hub, stated_with_notes());
        assert!(is_in_none(&hub), "nothing says yet what is in the project");
        hears(&mut hub, stated_with_notes());
        let [first, second] = answers;
        hears(&mut hub, first);
        assert!(is_in_none(&hub) && !is_discovered(&hub));
        assert_eq!(hub.outside().count(), 1, "once");
        hears(&mut hub, second);

        assert!(!is_in_none(&hub) && is_discovered(&hub));
    }
}

#[test]
fn what_was_in_a_project_from_the_start_is_never_listed_in_none() {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default()).looking_outside();
    hears(&mut hub, stated_with_notes());

    let found = Ok(vec![outside()]);
    hears(&mut hub, Input::OutsideFound { found });

    assert_eq!(hub.outside().count(), 0);
}

#[test]
fn a_tree_says_that_it_is_not_whole_until_the_first_search_of_everything_ended() {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default()).looking_outside();
    assert_eq!(hub.tree().search, TreeSearch::First);

    hears(&mut hub, stated());
    let loaded = Ok(KeptWorkspaces::default());
    let project = kp();
    hears(&mut hub, Input::Loaded { project, loaded });
    let found = Ok(vec![outside()]);
    hears(&mut hub, Input::OutsideFound { found });
    assert_eq!(hub.tree().search, TreeSearch::First);
    hears(&mut hub, search_found());

    assert_eq!(hub.tree().search, TreeSearch::Done);
    hears(&mut hub, stated_with_notes());
    assert_eq!(hub.tree().search, TreeSearch::First, "nobody saw `notes`");
}

#[test]
fn what_is_in_no_project_is_not_known_until_a_search_of_it_did_not_fail() {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default()).looking_outside();
    let searched = |hub: &mut Workspaces, found| {
        hears(hub, Input::OutsideDue);
        hears(hub, Input::OutsideFound { found });
        let tree = hub.tree();
        (tree.search, tree.known)
    };
    let failed = || {
        Err(FindOutsideError {
            reason: "the sessions could not be listed".into(),
        })
    };

    let first = searched(&mut hub, failed());
    let second = searched(&mut hub, Ok(vec![outside()]));
    let third = searched(&mut hub, failed());

    assert_eq!(first, (TreeSearch::Done, TreeKnown::WhatCouldBeRead));
    assert_eq!(second, (TreeSearch::Done, TreeKnown::All));
    assert_eq!(third, (TreeSearch::Done, TreeKnown::All), "as known");
}

#[test]
fn whoever_begins_to_look_has_everything_searched_and_the_tree_says_so_meanwhile() {
    let mut hub = hub_that_looks_outside();

    let looked = hears(&mut hub, Input::LookedAt);

    assert!(looked.contains(&Output::SearchOutside));
    assert!(
        looked
            .iter()
            .any(|output| matches!(output, Output::Search { .. }))
    );
    assert_eq!(hub.tree().search, TreeSearch::Again);
    assert_eq!(hub.outside().count(), 1, "what was known stays");
    hears(&mut hub, search_found());
    assert_eq!(hub.tree().search, TreeSearch::Again);
    hears(&mut hub, Input::OutsideFound { found: Ok(vec![]) });
    assert_eq!(hub.tree().search, TreeSearch::Done);

    let due = hears(&mut hub, Input::OutsideDue);
    assert_eq!(due, [Output::SearchOutside]);
    assert_eq!(
        hub.tree().search,
        TreeSearch::Done,
        "that one is for nobody"
    );
}

#[test]
fn a_project_whose_directory_is_gone_says_so_and_both_ways_out_and_each_of_them_is_one() {
    let searched = |directory: &str, checkouts| Input::Found {
        directory: directory.into(),
        checkouts,
    };
    let gone = || FoundCheckouts {
        unreadable: BTreeMap::from([("/git/kp".into(), "it is not there".into())]),
        ..FoundCheckouts::default()
    };
    let with_a_clone = |path: &str| FoundCheckouts {
        worktrees: vec![found(path, WorktreeKind::Clone)],
        ..FoundCheckouts::default()
    };
    let without_directory = |workspaces| {
        let hub = hub_that_finds(keeps(workspaces), searched("/git/kp", gone()));
        let left = hub.left_in(&kp());
        (hub, left)
    };
    let looks_at_its_work = |hub: &mut Workspaces| {
        let ends = Request::End {
            workspace: at("kp/authz"),
            how: End::Remove,
            consent: Consent::default(),
            caller: None,
        };
        let outputs = hears(
            hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request: ends,
            },
        );
        matches!(outputs[..], [Output::ReadWork { .. }])
    };

    let (mut back, refused) = without_directory(vec![workspace("kp/authz")]);
    let ends_without = looks_at_its_work(&mut back);
    hears(&mut back, Input::SearchNow);
    hears(&mut back, searched("/git/kp", with_a_clone("/git/kp/main")));
    let (mut elsewhere, _) = without_directory(vec![workspace("kp/authz")]);
    hears(&mut elsewhere, stated_at("/mnt/kp"));
    hears(
        &mut elsewhere,
        searched("/mnt/kp", with_a_clone("/mnt/kp/main")),
    );
    let (_, with_none) = without_directory(vec![]);

    let refused = refused.expect_err("one is left");
    assert_eq!(
        refused,
        LeftInError::NotSearched {
            project: kp(),
            path: "/git/kp".into(),
            reason: "it is not there".into(),
        }
    );
    let said = refused.to_string();
    for says in [
        "`/git/kp` cannot be read: it is not there",
        "Bring its directory back",
        "`komrade project set kp --dir <path>`",
        "searched again within five minutes",
    ] {
        assert!(said.contains(says), "{said}");
    }
    assert!(!ends_without);
    assert!(looks_at_its_work(&mut back));
    assert!(looks_at_its_work(&mut elsewhere));
    assert_eq!(with_none, Ok(BTreeSet::new()));
}
