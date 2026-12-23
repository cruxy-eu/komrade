//! What was cut off when a daemon ended, finished by the one that starts next, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{
    Address, BranchName, FactoryName, MachineName, RemoteUrl, Repository, WorkspaceAddress,
};
use komrade_workspaces::{
    Answer, AtPath, BranchNaming, BranchStart, End, EndWorkspaceError, FactoryUnavailable,
    FirstSession, FoundCheckouts, FoundWorktree, HubFactory, IfWorkIsLost, Input, KeptWorkspaces,
    MakeWorktreeError, Output, Placement, ReadWorktreeError, RemoveWorktreeError, Request,
    RequestId, StartWorkspace, StartWorkspaceError, Taken, Unfinished, WorkAt, WorkToLose,
    Workspace, WorkspaceDir, WorkspaceRepository, Workspaces, WorkspacesEvent, WorktreeKind,
    WorktreeToMake,
};

const PLATFORM: &str = "github.com/acme/platform";
const DOCS: &str = "github.com/acme/docs";
const LINKS: &str = "/git/kp/fix-links";
const ID: RequestId = RequestId::new(1);

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_900_000_000, 0).expect("a moment")
}

/// What follows from `input`, but for the tree, which `tests/tree.rs` looks at.
fn hears(hub: &mut Workspaces, input: Input) -> Vec<Output> {
    let mut outputs = hub.handle(input, now());
    outputs.retain(|output| !matches!(output, Output::Emit(WorkspacesEvent::TreeStated { .. })));
    outputs
}

fn kp() -> FactoryName {
    FactoryName::new("kp").expect("a factory name")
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

fn branch(text: &str) -> BranchName {
    text.parse().expect("a branch")
}

fn repository(text: &str) -> Repository {
    text.parse().expect("a repository")
}

fn found(path: &str, of: &str, on: &str, kind: WorktreeKind) -> FoundWorktree {
    FoundWorktree {
        path: path.into(),
        origin: Some(RemoteUrl::ssh(&repository(of))),
        branch: Some(branch(on)),
        kind,
    }
}

/// The worktree of `kp/fix-links` when it touches the platform alone, with `on` checked out.
fn links_worktree(of: &str, on: &str) -> FoundWorktree {
    found(LINKS, of, on, WorktreeKind::Linked)
}

/// The clones of the platform and of the docs.
fn clones() -> Vec<FoundWorktree> {
    vec![
        found("/git/kp/docs", DOCS, "main", WorktreeKind::Clone),
        found("/git/kp/main", PLATFORM, "main", WorktreeKind::Clone),
    ]
}

/// The workspace `kp/fix-links` on `repositories`, as it was kept with `unfinished`.
fn links(repositories: &[&str], unfinished: Option<Unfinished>) -> Workspace {
    Workspace {
        metadata: Workspace::with_worktrees(),
        address: at("kp/fix-links"),
        machine: laptop(),
        directory: WorkspaceDir::new(Path::new("fix-links")).expect("a directory"),
        title: "fix links".into(),
        prompt: Some("fix links".into()),
        placement: Placement::Anywhere,
        parent: None,
        first_session: Some(FirstSession::Shell),
        repositories: repositories
            .iter()
            .map(|text| WorkspaceRepository {
                repository: repository(text),
                branches: vec![branch("fix/links")],
                base: None,
            })
            .collect(),
        archived_at: None,
        unfinished,
    }
}

fn ending(if_work_is_lost: IfWorkIsLost) -> Option<Unfinished> {
    Some(Unfinished::Ending { if_work_is_lost })
}

/// `kp/fix-links` on the platform, whose removal was cut off.
fn going(if_work_is_lost: IfWorkIsLost) -> Workspace {
    let mut workspace = links(&[PLATFORM], ending(if_work_is_lost));
    workspace.metadata.delete(now());
    workspace
}

/// The hub of a daemon that starts, where `kp`, at `/git/kp`, has `kept`, and has yet to search its directory.
fn starts(kept: &[Workspace]) -> Workspaces {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    declare(&mut hub, kept);
    hub
}

/// `kp`, with its `directory` on this machine.
fn kp_in(directory: Option<&str>) -> HubFactory {
    HubFactory {
        name: kp(),
        aliases: BTreeSet::new(),
        directory: directory.map(Into::into),
        repositories: BTreeSet::new(),
        default_repositories: BTreeSet::new(),
    }
}

/// `kp` is declared, at `/git/kp`, and has `kept`.
fn declare(hub: &mut Workspaces, kept: &[Workspace]) {
    let factories = vec![kp_in(Some("/git/kp"))];
    hears(hub, Input::FactoriesStated { factories });
    let loaded = Ok(KeptWorkspaces {
        workspaces: kept.to_vec(),
        retired: BTreeSet::new(),
    });
    let factory = kp();
    hears(hub, Input::Loaded { factory, loaded });
}

/// The hub of a daemon that started, and found the clones and `worktrees`.
fn hub(kept: &[Workspace], worktrees: Vec<FoundWorktree>) -> Workspaces {
    let mut hub = starts(kept);
    search(&mut hub, worktrees);
    hub
}

/// The search finds the clones and `worktrees`.
fn search(hub: &mut Workspaces, worktrees: Vec<FoundWorktree>) {
    let checkouts = FoundCheckouts {
        worktrees: clones().into_iter().chain(worktrees).collect(),
        ..FoundCheckouts::default()
    };
    hears(
        hub,
        Input::Found {
            directory: "/git/kp".into(),
            checkouts,
        },
    );
}

fn finish(hub: &mut Workspaces, workspace: &str) -> Vec<Output> {
    let request = Request::Finish {
        workspace: at(workspace),
    };
    hears(hub, Input::Asked { id: ID, request })
}

/// The worktree of `kp/fix-links` as it is read, with `on` checked out.
fn work_at_links(on: &str, uncommitted: usize) -> WorkAt {
    WorkAt {
        path: LINKS.into(),
        repository: Some(repository(PLATFORM)),
        branch: Some(branch(on)),
        work: WorkToLose {
            uncommitted,
            unpushed: 0,
        },
        holds: None,
    }
}

fn work_read(hub: &mut Workspaces, work: Vec<WorkAt>) -> Vec<Output> {
    let work = Ok(work);
    hears(hub, Input::WorkRead { id: ID, work })
}

fn saved(hub: &mut Workspaces) -> Vec<Output> {
    let saved = Ok(());
    hears(hub, Input::Saved { id: ID, saved })
}

/// What was read of the clone of the platform, which has `branches`, and of the directory of the factory.
fn taken(branches: &[&str], entries: &[&str]) -> Input {
    let branches = branches.iter().copied().map(branch).collect();
    Input::TakenRead {
        id: ID,
        taken: Ok(Taken {
            branches: BTreeMap::from([("/git/kp/main".into(), branches)]),
            entries: entries.iter().map(ToString::to_string).collect(),
        }),
    }
}

fn answer(answer: Answer) -> Output {
    Output::Answer { id: ID, answer }
}

fn not_started(error: StartWorkspaceError) -> [Output; 1] {
    [answer(Answer::Started(Err(error)))]
}

fn unfinished(hub: &Workspaces) -> Vec<String> {
    hub.unfinished()
        .map(|workspace| workspace.address.to_string())
        .collect()
}

#[test]
fn a_start_that_was_cut_off_between_two_worktrees_makes_the_other_one_once() {
    let platform = found(
        "/git/kp/fix-links/platform",
        PLATFORM,
        "fix/links",
        WorktreeKind::Linked,
    );
    let making = links(&[PLATFORM, DOCS], Some(Unfinished::Making));
    let made = links(&[PLATFORM, DOCS], None);
    let mut hub = hub(&[making], vec![platform]);

    let listed = unfinished(&hub);
    let reading = finish(&mut hub, "kp/fix-links");
    let making = hears(
        &mut hub,
        Input::TakenRead {
            id: ID,
            taken: Ok(Taken {
                branches: BTreeMap::from([("/git/kp/docs".into(), [branch("main")].into())]),
                entries: ["platform".to_owned()].into(),
            }),
        },
    );
    let made_all = Ok(());
    let keeping = hears(
        &mut hub,
        Input::WorktreesMade {
            id: ID,
            made: made_all,
        },
    );
    let done = saved(&mut hub);
    let again = finish(&mut hub, "kp/fix-links");

    assert_eq!(listed, ["kp/fix-links"]);
    assert_eq!(
        reading,
        [Output::ReadTaken {
            id: ID,
            clones: vec!["/git/kp/docs".into()],
            folder: LINKS.into(),
        }]
    );
    assert_eq!(
        making,
        [Output::MakeWorktrees {
            id: ID,
            worktrees: vec![WorktreeToMake {
                clone: "/git/kp/docs".into(),
                path: "/git/kp/fix-links/docs".into(),
                branch: branch("fix/links"),
                start: BranchStart::DefaultBranch,
                at_path: AtPath::Nothing,
            }],
        }]
    );
    assert_eq!(
        keeping,
        [Output::Save {
            id: ID,
            workspace: made.clone(),
        }]
    );
    assert_eq!(
        done,
        [
            Output::Emit(WorkspacesEvent::WorkspaceMade {
                workspace: made.clone(),
                directory: LINKS.into(),
            }),
            answer(Answer::Started(Ok(made))),
        ]
    );
    assert_eq!(
        again,
        [answer(Answer::NothingToFinish {
            workspace: at("kp/fix-links")
        })]
    );
    assert_eq!(unfinished(&hub), Vec::<String>::new());
}

#[test]
fn a_start_that_was_cut_off_after_its_last_worktree_only_says_so() {
    let making = links(&[PLATFORM], Some(Unfinished::Making));
    let mut hub = hub(&[making], vec![links_worktree(PLATFORM, "other")]);

    let keeping = finish(&mut hub, "kp/fix-links");

    assert_eq!(
        keeping,
        [Output::Save {
            id: ID,
            workspace: links(&[PLATFORM], None),
        }]
    );
}

#[test]
fn a_missing_worktree_has_its_branch_when_that_is_there_and_makes_it_from_its_base_otherwise() {
    let start = |base: Option<&str>, branches: &[&str]| {
        let mut making = links(&[PLATFORM], Some(Unfinished::Making));
        making.repositories[0].base = base.map(branch);
        let mut hub = hub(&[making], vec![]);
        finish(&mut hub, "kp/fix-links");
        match hears(&mut hub, taken(branches, &["main"])).as_slice() {
            [Output::MakeWorktrees { worktrees, .. }] => Ok(worktrees[0].start.clone()),
            [
                Output::Answer {
                    answer: Answer::Started(Err(error)),
                    ..
                },
            ] => Err(error.clone()),
            other => panic!("neither made nor refused: {other:?}"),
        }
    };
    let users = || branch("feat/users");

    assert_eq!(start(None, &["main"]), Ok(BranchStart::DefaultBranch));
    assert_eq!(
        start(Some("feat/users"), &["main", "feat/users"]),
        Ok(BranchStart::Branch { base: users() })
    );
    assert_eq!(
        start(Some("feat/users"), &["main", "fix/links"]),
        Ok(BranchStart::Existing),
        "its base may be gone by then"
    );
    assert_eq!(
        start(Some("feat/users"), &["main"]),
        Err(StartWorkspaceError::NoBase { branch: users() })
    );
}

#[test]
fn what_is_in_the_place_of_a_missing_worktree_is_left_alone() {
    let making = [links(&[PLATFORM], Some(Unfinished::Making))];
    let taken_path = || StartWorkspaceError::PathTaken { path: LINKS.into() };

    let mut with_a_directory = hub(&making, vec![]);
    finish(&mut with_a_directory, "kp/fix-links");
    let directory = hears(
        &mut with_a_directory,
        taken(&["main"], &["main", "fix-links"]),
    );
    let other = finish(
        &mut hub(&making, vec![links_worktree(DOCS, "fix/links")]),
        "kp/fix-links",
    );
    let moved_to = "/git/kp/moved";
    let moved = found(moved_to, PLATFORM, "fix/links", WorktreeKind::Linked);
    let moved = finish(&mut hub(&making, vec![moved]), "kp/fix-links");

    assert_eq!(directory, not_started(taken_path()));
    assert_eq!(other, not_started(taken_path()));
    assert_eq!(
        moved,
        not_started(StartWorkspaceError::BranchElsewhere {
            branch: branch("fix/links"),
            path: moved_to.into(),
        })
    );
}

#[test]
fn a_worktree_that_git_was_cut_off_while_making_is_made_in_its_place_when_it_is_the_same_one() {
    let half_made = |of, on| found(LINKS, of, on, WorktreeKind::HalfMade);
    let making = [links(&[PLATFORM], Some(Unfinished::Making))];
    let mut same = hub(&making, vec![half_made(PLATFORM, "fix/links")]);

    let discovered = same.discovered().count();
    finish(&mut same, "kp/fix-links");
    let made = hears(
        &mut same,
        taken(&["main", "fix/links"], &["main", "fix-links"]),
    );

    assert_eq!(discovered, 2, "the clones alone");
    assert_eq!(
        made,
        [Output::MakeWorktrees {
            id: ID,
            worktrees: vec![WorktreeToMake {
                clone: "/git/kp/main".into(),
                path: LINKS.into(),
                branch: branch("fix/links"),
                start: BranchStart::Existing,
                at_path: AtPath::HalfMade {
                    within: "/git/kp".into(),
                },
            }],
        }]
    );
    for other in [half_made(PLATFORM, "other"), half_made(DOCS, "fix/links")] {
        assert_eq!(
            finish(&mut hub(&making, vec![other]), "kp/fix-links"),
            not_started(StartWorkspaceError::PathTaken { path: LINKS.into() })
        );
    }
}

#[test]
fn a_worktree_that_was_made_and_removed_by_hand_is_not_made_again() {
    let mut hub = hub(&[links(&[PLATFORM], None)], vec![]);

    assert_eq!(unfinished(&hub), Vec::<String>::new());
    assert_eq!(
        finish(&mut hub, "kp/fix-links"),
        [answer(Answer::NothingToFinish {
            workspace: at("kp/fix-links")
        })]
    );
}

#[test]
fn a_clone_that_is_gone_is_made_before_the_missing_worktree() {
    let api = "github.com/acme/api";
    let mut hub = hub(&[links(&[api], Some(Unfinished::Making))], vec![]);
    let path = PathBuf::from("/git/kp/api");

    let cloning = finish(&mut hub, "kp/fix-links");
    let cloned = Ok(Some(branch("main")));
    let then = hears(
        &mut hub,
        Input::Cloned {
            path: path.clone(),
            cloned,
        },
    );

    assert_eq!(
        cloning,
        [Output::Clone {
            url: RemoteUrl::ssh(&repository(api)),
            path: path.clone(),
        }]
    );
    assert_eq!(
        then,
        [Output::ReadTaken {
            id: ID,
            clones: vec![path],
            folder: "/git/kp".into(),
        }]
    );
}

/// What the hub does once `outputs` withdrew that the work of `kp/fix-links` may be lost.
fn withdrawn(hub: &mut Workspaces, outputs: &[Output]) -> Vec<Output> {
    assert_eq!(
        outputs,
        [Output::Save {
            id: ID,
            workspace: going(IfWorkIsLost::Refuse),
        }]
    );
    saved(hub)
}

#[test]
fn a_removal_that_was_cut_off_loses_work_only_when_it_was_forced_and_the_branch_is_the_same_now() {
    let read = |if_work_is_lost, on| {
        let kept = [going(if_work_is_lost)];
        let mut hub = hub(&kept, vec![links_worktree(PLATFORM, "fix/links")]);
        finish(&mut hub, "kp/fix-links");
        let outputs = work_read(&mut hub, vec![work_at_links(on, 1)]);
        (hub, outputs)
    };
    let refused = |on| {
        [answer(Answer::Ended(Err(
            EndWorkspaceError::WorkWouldBeLost {
                workspace: at("kp/fix-links"),
                worktrees: vec![work_at_links(on, 1)],
            },
        )))]
    };

    let (_, careful) = read(IfWorkIsLost::Refuse, "fix/links");
    let (mut switched, withdraws) = read(IfWorkIsLost::LoseIt, "something/new");
    let (_, forced) = read(IfWorkIsLost::LoseIt, "fix/links");

    assert_eq!(careful, refused("fix/links"));
    assert_eq!(
        withdrawn(&mut switched, &withdraws),
        refused("something/new")
    );
    assert_eq!(
        forced,
        [Output::Save {
            id: ID,
            workspace: going(IfWorkIsLost::LoseIt),
        }]
    );
}

#[test]
fn a_removal_that_was_cut_off_refuses_when_a_worktree_holds_another_repository_unless_it_was_forced()
 {
    let nested = PathBuf::from("/git/kp/fix-links/.claude/worktrees/one");
    let at_links = WorkAt {
        holds: Some(nested.clone()),
        ..work_at_links("fix/links", 0)
    };
    let read = |if_work_is_lost| {
        let mut hub = hub(
            &[going(if_work_is_lost)],
            vec![links_worktree(PLATFORM, "fix/links")],
        );
        finish(&mut hub, "kp/fix-links");
        work_read(&mut hub, vec![at_links.clone()])
    };

    assert_eq!(
        read(IfWorkIsLost::Refuse),
        [answer(Answer::Ended(Err(
            EndWorkspaceError::HoldsRepository {
                workspace: at("kp/fix-links"),
                repository: nested,
                worktrees: vec![at_links.clone()],
            }
        )))]
    );
    assert_eq!(
        read(IfWorkIsLost::LoseIt),
        [Output::Save {
            id: ID,
            workspace: going(IfWorkIsLost::LoseIt),
        }]
    );
}

#[test]
fn a_forced_removal_that_failed_is_not_forced_when_it_is_tried_again() {
    let there = || vec![links_worktree(PLATFORM, "fix/links")];
    let mut first = hub(&[links(&[PLATFORM], None)], there());
    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        if_work_is_lost: IfWorkIsLost::LoseIt,
    };
    hears(&mut first, Input::Asked { id: ID, request });
    saved(&mut first);
    let error = RemoveWorktreeError::NotRemoved {
        path: LINKS.into(),
        reason: "it is locked".into(),
    };
    let removed = Err(error.clone());
    let failed = hears(&mut first, Input::WorktreesRemoved { id: ID, removed });
    let answered = withdrawn(&mut first, &failed);

    let kept = first.of_factory(&kp()).cloned().collect::<Vec<_>>();
    let mut next = hub(&kept, there());
    finish(&mut next, "kp/fix-links");
    let refused = work_read(&mut next, vec![work_at_links("fix/links", 1)]);

    assert_eq!(
        answered,
        [answer(Answer::Ended(Err(
            EndWorkspaceError::WorktreeLeft {
                workspace: at("kp/fix-links"),
                error: Box::new(error),
            }
        )))]
    );
    assert!(
        matches!(
            refused.as_slice(),
            [Output::Answer {
                answer: Answer::Ended(Err(EndWorkspaceError::WorkWouldBeLost { .. })),
                ..
            }]
        ),
        "{refused:?}"
    );
}

#[test]
fn a_forced_removal_that_was_cut_off_leaves_what_cannot_be_read() {
    let mut hub = hub(&[going(IfWorkIsLost::LoseIt)], vec![]);
    let error = ReadWorktreeError::NotRead {
        path: LINKS.into(),
        reason: "its clone does not know it".into(),
    };

    let reading = finish(&mut hub, "kp/fix-links");
    let work = Err(error.clone());
    let failed = hears(&mut hub, Input::WorkRead { id: ID, work });
    let left = withdrawn(&mut hub, &failed);

    assert_eq!(
        reading,
        [Output::ReadWork {
            id: ID,
            worktrees: vec![LINKS.into()],
            within: "/git/kp".into(),
        }]
    );
    assert_eq!(
        left,
        [answer(Answer::Ended(Err(EndWorkspaceError::NotRead {
            workspace: at("kp/fix-links"),
            reason: error.to_string(),
        })))]
    );
}

/// A search that found nothing at all in the directory of `kp`.
fn search_that_finds_it_empty(hub: &mut Workspaces) {
    let checkouts = FoundCheckouts {
        empty: BTreeSet::from(["/git/kp".into()]),
        ..FoundCheckouts::default()
    };
    let directory = "/git/kp".into();
    hears(
        hub,
        Input::Found {
            directory,
            checkouts,
        },
    );
}

fn remove_links(hub: &mut Workspaces, if_work_is_lost: IfWorkIsLost) -> Vec<Output> {
    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        if_work_is_lost,
    };
    hears(hub, Input::Asked { id: ID, request })
}

#[test]
fn a_removal_that_finds_nothing_and_no_proof_ends_only_when_i_force_it() {
    let reason = || "`/git/kp` is empty, so its disk may be missing".to_owned();
    let mut hub = starts(&[going(IfWorkIsLost::LoseIt)]);
    search_that_finds_it_empty(&mut hub);
    let by_itself = unfinished(&hub);

    remove_links(&mut hub, IfWorkIsLost::Refuse);
    let unseen = Err(ReadWorktreeError::NothingFound {
        path: LINKS.into(),
        reason: reason(),
    });
    let work = unseen;
    let outputs = hears(&mut hub, Input::WorkRead { id: ID, work });
    let unforced = withdrawn(&mut hub, &outputs);

    remove_links(&mut hub, IfWorkIsLost::LoseIt);
    saved(&mut hub);
    let removed = Err(RemoveWorktreeError::NothingFound {
        path: LINKS.into(),
        reason: reason(),
    });
    let forgetting = hears(&mut hub, Input::WorktreesRemoved { id: ID, removed });
    let forgotten = Ok(());
    let forced = hears(&mut hub, Input::Forgotten { id: ID, forgotten });

    assert_eq!(by_itself, [""; 0], "nothing is tried by itself");
    let [
        Output::Answer {
            answer: Answer::Ended(Err(error)),
            ..
        },
    ] = unforced.as_slice()
    else {
        panic!("not refused: {unforced:?}");
    };
    assert_eq!(
        error,
        &EndWorkspaceError::NothingFound {
            workspace: at("kp/fix-links"),
            path: LINKS.into(),
            reason: reason(),
        }
    );
    assert!(error.to_string().contains("Force it"), "{error}");
    assert!(
        matches!(forgetting.as_slice(), [Output::Forget { .. }]),
        "{forgetting:?}"
    );
    assert!(
        matches!(
            forced.last(),
            Some(Output::Answer {
                answer: Answer::EndedUnseen { path, .. },
                ..
            }) if path == Path::new(LINKS)
        ),
        "{forced:?}"
    );
    assert_eq!(hub.of_factory(&kp()).count(), 0);
}

#[test]
fn a_forced_removal_that_was_cut_off_is_not_my_word_that_what_is_missing_is_gone() {
    let mut hub = hub(&[going(IfWorkIsLost::LoseIt)], vec![]);
    finish(&mut hub, "kp/fix-links");
    work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
    saved(&mut hub);

    let removed = Err(RemoveWorktreeError::NothingFound {
        path: LINKS.into(),
        reason: "its clone may be elsewhere".into(),
    });
    let outputs = hears(&mut hub, Input::WorktreesRemoved { id: ID, removed });
    let left = withdrawn(&mut hub, &outputs);

    assert!(
        matches!(
            left.as_slice(),
            [Output::Answer {
                answer: Answer::Ended(Err(EndWorkspaceError::NothingFound { .. })),
                ..
            }]
        ),
        "{left:?}"
    );
    assert_eq!(hub.of_factory(&kp()).count(), 1);
}

#[test]
fn nothing_is_made_in_a_factory_that_is_empty_and_was_not() {
    let start = || Input::Asked {
        id: ID,
        request: Request::Start(StartWorkspace {
            factory: kp(),
            folders: vec![],
            prompt: "fix links".into(),
            name: None,
            repositories: vec![repository(PLATFORM)],
            base: None,
            parent: None,
            placement: Placement::Anywhere,
            first_session: None,
        }),
    };
    let named = |hub: &mut Workspaces| {
        let factories = vec![HubFactory {
            repositories: BTreeSet::from([PLATFORM.parse().expect("a repository")]),
            ..kp_in(Some("/git/kp"))
        }];
        hears(hub, Input::FactoriesStated { factories });
    };
    let emptied = not_started(StartWorkspaceError::Unavailable {
        factory: kp(),
        error: FactoryUnavailable::Emptied {
            path: "/git/kp".into(),
        },
    });

    let making = links(&[PLATFORM], Some(Unfinished::Making));
    let mut cut_off = starts(std::slice::from_ref(&making));
    named(&mut cut_off);
    search_that_finds_it_empty(&mut cut_off);
    let mut with_worktrees = hub(&[], vec![]);
    named(&mut with_worktrees);
    search_that_finds_it_empty(&mut with_worktrees);
    let mut fresh = starts(&[]);
    named(&mut fresh);
    search_that_finds_it_empty(&mut fresh);

    assert_eq!(unfinished(&cut_off), [""; 0]);
    assert_eq!(hears(&mut cut_off, start()), emptied);
    assert_eq!(hears(&mut with_worktrees, start()), emptied);
    let started = hears(&mut fresh, start());
    assert!(
        matches!(started.as_slice(), [Output::Clone { .. }]),
        "{started:?}"
    );

    // Its disk is back.
    search(&mut cut_off, vec![]);
    assert_eq!(unfinished(&cut_off), ["kp/fix-links"]);
}

#[test]
fn a_removal_that_was_cut_off_never_touches_the_worktree_of_another_repository() {
    let kept = [going(IfWorkIsLost::LoseIt)];
    let mut hub = hub(&kept, vec![links_worktree(DOCS, "fix/links")]);

    assert_eq!(
        finish(&mut hub, "kp/fix-links"),
        [Output::ReadWork {
            id: ID,
            worktrees: vec![],
            within: "/git/kp".into(),
        }]
    );
}

#[test]
fn what_could_not_be_finished_stays_unfinished_and_can_be_removed_around_what_is_in_the_way() {
    let making = links(&[PLATFORM], Some(Unfinished::Making));
    let clone = found(LINKS, PLATFORM, "main", WorktreeKind::Clone);

    for in_the_way in [links_worktree(DOCS, "main"), clone] {
        let mut hub = hub(std::slice::from_ref(&making), vec![in_the_way]);
        let failed = finish(&mut hub, "kp/fix-links");
        let listed = unfinished(&hub);
        let kept = hub.of_factory(&kp()).cloned().collect::<Vec<_>>();
        let request = Request::End {
            workspace: at("kp/fix-links"),
            how: End::Remove,
            if_work_is_lost: IfWorkIsLost::LoseIt,
        };
        hears(&mut hub, Input::Asked { id: ID, request });
        let removing = saved(&mut hub);

        assert_eq!(
            failed,
            not_started(StartWorkspaceError::PathTaken { path: LINKS.into() })
        );
        assert_eq!(listed, Vec::<String>::new());
        assert_eq!(kept, std::slice::from_ref(&making));
        assert_eq!(
            removing,
            [Output::RemoveWorktrees {
                id: ID,
                worktrees: vec![],
                within: "/git/kp".into(),
                directory_above: None,
                if_work_is_lost: IfWorkIsLost::LoseIt,
            }]
        );
    }
}

#[test]
fn a_worktree_that_is_gone_while_the_others_were_being_made_is_made_again_on_its_branch() {
    let making = links(&[PLATFORM, DOCS], Some(Unfinished::Making));
    let mut hub = hub(&[making], vec![]);
    let branches = |names: &[&str]| names.iter().copied().map(branch).collect::<BTreeSet<_>>();

    finish(&mut hub, "kp/fix-links");
    let making = hears(
        &mut hub,
        Input::TakenRead {
            id: ID,
            taken: Ok(Taken {
                branches: BTreeMap::from([
                    ("/git/kp/main".into(), branches(&["main", "fix/links"])),
                    ("/git/kp/docs".into(), branches(&["main"])),
                ]),
                entries: BTreeSet::new(),
            }),
        },
    );

    let worktree = |clone: &str, path: &str, start| WorktreeToMake {
        clone: clone.into(),
        path: path.into(),
        branch: branch("fix/links"),
        start,
        at_path: AtPath::Nothing,
    };
    assert_eq!(
        making,
        [Output::MakeWorktrees {
            id: ID,
            worktrees: vec![
                worktree(
                    "/git/kp/main",
                    "/git/kp/fix-links/platform",
                    BranchStart::Existing
                ),
                worktree(
                    "/git/kp/docs",
                    "/git/kp/fix-links/docs",
                    BranchStart::DefaultBranch
                ),
            ],
        }]
    );
}

#[test]
fn a_removal_that_was_cut_off_before_its_record_went_ends_with_that() {
    let mut hub = hub(&[going(IfWorkIsLost::LoseIt)], vec![]);

    finish(&mut hub, "kp/fix-links");
    work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
    saved(&mut hub);
    let removed = Ok(());
    let forgets = hears(&mut hub, Input::WorktreesRemoved { id: ID, removed });
    let forgotten = Ok(());
    hears(&mut hub, Input::Forgotten { id: ID, forgotten });

    assert_eq!(
        forgets,
        [Output::Forget {
            id: ID,
            workspace: at("kp/fix-links"),
        }]
    );
    assert_eq!(hub.of_factory(&kp()).count(), 0);
    assert_eq!(
        finish(&mut hub, "kp/fix-links"),
        [answer(Answer::NothingToFinish {
            workspace: at("kp/fix-links")
        })]
    );
}

#[test]
fn an_archive_is_finished_when_it_was_cut_off_and_left_alone_when_it_ended() {
    let archived = |unfinished| Workspace {
        archived_at: Some(now()),
        ..links(&[PLATFORM], unfinished)
    };
    let there = || vec![links_worktree(PLATFORM, "fix/links")];
    let ended = hub(&[archived(None)], there());
    let mut cut_off = hub(&[archived(ending(IfWorkIsLost::LoseIt))], there());

    finish(&mut cut_off, "kp/fix-links");
    work_read(&mut cut_off, vec![work_at_links("fix/links", 1)]);
    let removing = saved(&mut cut_off);
    let removed = Ok(());
    let keeping = hears(&mut cut_off, Input::WorktreesRemoved { id: ID, removed });
    let done = saved(&mut cut_off);

    assert_eq!(
        unfinished(&ended),
        Vec::<String>::new(),
        "the worktree there was made by hand since"
    );
    assert_eq!(
        removing,
        [Output::RemoveWorktrees {
            id: ID,
            worktrees: vec![LINKS.into()],
            within: "/git/kp".into(),
            directory_above: None,
            if_work_is_lost: IfWorkIsLost::LoseIt,
        }]
    );
    assert_eq!(
        keeping,
        [Output::Save {
            id: ID,
            workspace: archived(None),
        }]
    );
    assert_eq!(
        done,
        [
            Output::Emit(WorkspacesEvent::WorkspaceArchived {
                workspace: archived(None),
            }),
            answer(Answer::Ended(Ok(archived(None)))),
        ]
    );
}

#[test]
fn what_was_cut_off_is_listed_once_its_directory_was_searched_and_until_it_was_tried() {
    let making = links(&[PLATFORM], Some(Unfinished::Making));
    let authz = Workspace {
        address: at("kp/authz"),
        directory: WorkspaceDir::new(Path::new("authz")).expect("a directory"),
        ..making.clone()
    };
    let before = unfinished(&starts(std::slice::from_ref(&making)));
    let mut hub = hub(&[making, authz], vec![]);
    let error = MakeWorktreeError::NotMade {
        path: LINKS.into(),
        reason: "the disk is full".into(),
    };

    let both = unfinished(&hub);
    finish(&mut hub, "kp/fix-links");
    hears(&mut hub, taken(&["main"], &["main"]));
    let made = Err(error.clone());
    let failed = hears(&mut hub, Input::WorktreesMade { id: ID, made });
    let other = finish(&mut hub, "kp/authz");

    assert_eq!(before, Vec::<String>::new());
    assert_eq!(both, ["kp/authz", "kp/fix-links"]);
    assert_eq!(
        failed,
        not_started(StartWorkspaceError::NotMade {
            workspace: at("kp/fix-links"),
            error,
        })
    );
    assert!(
        matches!(other.as_slice(), [Output::ReadTaken { .. }]),
        "{other:?}"
    );
    assert_eq!(unfinished(&hub), Vec::<String>::new());
}

#[test]
fn a_request_that_comes_before_the_search_leaves_what_was_cut_off_to_be_finished_as_it_was_asked_for()
 {
    let forced = going(IfWorkIsLost::LoseIt);
    let refused = [answer(Answer::Ended(Err(EndWorkspaceError::NotLoaded {
        factory: kp(),
    })))];

    for request in [
        Request::End {
            workspace: at("kp/fix-links"),
            how: End::Archive,
            if_work_is_lost: IfWorkIsLost::Refuse,
        },
        Request::Finish {
            workspace: at("kp/fix-links"),
        },
    ] {
        let mut hub = starts(std::slice::from_ref(&forced));
        let early = hears(&mut hub, Input::Asked { id: ID, request });
        search(&mut hub, vec![links_worktree(PLATFORM, "fix/links")]);
        let listed = unfinished(&hub);
        finish(&mut hub, "kp/fix-links");
        let goes_on = work_read(&mut hub, vec![work_at_links("fix/links", 1)]);

        assert_eq!(early, refused);
        assert_eq!(listed, ["kp/fix-links"]);
        assert_eq!(
            goes_on,
            [Output::Save {
                id: ID,
                workspace: forced.clone(),
            }]
        );
    }
}

#[test]
fn an_end_that_is_refused_before_anything_was_tried_leaves_what_was_cut_off_as_it_is() {
    let forced = going(IfWorkIsLost::LoseIt);
    let mut hub = starts(std::slice::from_ref(&forced));
    let factories = vec![kp_in(None)];
    hears(&mut hub, Input::FactoriesStated { factories });

    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        if_work_is_lost: IfWorkIsLost::Refuse,
    };
    let refused = hears(&mut hub, Input::Asked { id: ID, request });

    assert_eq!(
        refused,
        [answer(Answer::Ended(Err(EndWorkspaceError::NoDirectory {
            factory: kp(),
        })))]
    );
    assert_eq!(unfinished(&hub), ["kp/fix-links"]);
    assert_eq!(hub.of_factory(&kp()).collect::<Vec<_>>(), [&forced]);
}

#[test]
fn a_factory_that_comes_back_has_nothing_tried_a_second_time() {
    let making = links(&[PLATFORM], Some(Unfinished::Making));
    let mut hub = hub(
        std::slice::from_ref(&making),
        vec![links_worktree(DOCS, "main")],
    );

    finish(&mut hub, "kp/fix-links");
    hears(&mut hub, Input::FactoriesStated { factories: vec![] });
    declare(&mut hub, std::slice::from_ref(&making));
    search(&mut hub, vec![links_worktree(DOCS, "main")]);

    assert_eq!(unfinished(&hub), Vec::<String>::new());
    let listed = hub.listed(&making);
    assert!(listed.not_finished.is_some(), "{listed:?}");
}
