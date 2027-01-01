//! What was cut off when a daemon ended, finished by the one that starts next, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{
    Address, AskedBy, BranchName, MachineName, ProjectName, RemoteUrl, Repository, WorkspaceAddress,
};
use komrade_workspaces::{
    AgentIs, Answer, AtPath, BranchAt, BranchNaming, BranchStart, Caller, Consent, End,
    EndWorkspaceError, FoundCheckouts, FoundWorktree, HeadAt, HubProject, IfOneFails, IfWorkIsLost,
    Input, KeptWorkspaces, Layout, Lobby, MakeWorktreeError, MayEnd, MergedAt, Nested,
    NestedNotKnown, Occupant, Output, Placement, Premises, ProjectUnavailable, ReadOccupantsError,
    ReadWorktreeError, RemoveWorktreeError, Request, RequestId, StartWorkspace,
    StartWorkspaceError, Taken, ToGiveUp, Unfinished, Unknown, VacateError, WorkAt, WorkToLose,
    Workspace, WorkspaceDir, WorkspaceRepository, WorkspaceStoreError, WorkspaceTitle, Workspaces,
    WorkspacesEvent, WorktreeKind, WorktreeToMake, WorktreeToRemove, WorktreesNotMade,
};
use komrade_workspaces_conformance::{a_workspace, changed};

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
    with_nobody_there(hub, outputs)
}

/// Answers that nothing runs in the workspace, when that is all that `outputs` ask.
fn with_nobody_there(hub: &mut Workspaces, outputs: Vec<Output>) -> Vec<Output> {
    match outputs.as_slice() {
        [Output::ReadOccupantsOf { id, .. }] => hears(
            hub,
            Input::OccupantsOfRead {
                id: *id,
                occupants: Ok(BTreeMap::new()),
            },
        ),
        _ => outputs,
    }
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
    a_workspace("kp/fix-links", |it| {
        it.layout = if repositories.len() > 1 {
            Layout::HoldsWorktrees
        } else {
            Layout::IsWorktree
        };
        it.title = WorkspaceTitle::new("fix links").expect("a title");
        it.prompt = Some("fix links".into());
        it.repositories = repositories
            .iter()
            .map(|text| WorkspaceRepository {
                repository: repository(text),
                branches: vec![branch("fix/links")],
                base: None,
            })
            .collect();
        it.placed_at = Some(now());
        it.unfinished = unfinished;
    })
}

fn ending(if_work_is_lost: IfWorkIsLost) -> Option<Unfinished> {
    Some(Unfinished::Ending { if_work_is_lost })
}

/// `kp/fix-links` on the platform, whose removal was cut off.
fn going(if_work_is_lost: IfWorkIsLost) -> Workspace {
    let going = links(&[PLATFORM], ending(if_work_is_lost));
    changed(going, |it| it.metadata.delete(now()))
}

/// The hub of a daemon that starts, where `kp`, at `/git/kp`, has `kept`, and has yet to search its directory.
fn starts(kept: &[Workspace]) -> Workspaces {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    declare(&mut hub, kept);
    hub
}

/// `kp`, with its `directory` on this machine.
fn kp_in(directory: Option<&str>) -> HubProject {
    HubProject {
        codes: BTreeMap::new(),
        name: kp(),
        aliases: BTreeSet::new(),
        directory: directory.map(Into::into),
        repositories: BTreeSet::new(),
        default_repositories: BTreeSet::new(),
    }
}

/// `kp` is declared, at `/git/kp`, and has `kept`.
fn declare(hub: &mut Workspaces, kept: &[Workspace]) {
    let projects = vec![kp_in(Some("/git/kp"))];
    hears(
        hub,
        Input::ProjectsStated {
            projects,
            elsewhere: BTreeMap::new(),
        },
    );
    let loaded = Ok(KeptWorkspaces {
        workspaces: kept.to_vec(),
        retired: BTreeSet::new(),
        ..KeptWorkspaces::default()
    });
    let project = kp();
    hears(hub, Input::Loaded { project, loaded });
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
    hears(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    )
}

/// The worktree of `kp/fix-links` as it is read, with `on` checked out.
fn work_at_links(on: &str, uncommitted: usize) -> WorkAt {
    WorkAt {
        path: LINKS.into(),
        is_there: true,
        repository: Some(repository(PLATFORM)),
        branch: Some(branch(on)),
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

/// That `kp/fix-links` ends only when `to_give_up` is agreed to.
fn needs(to_give_up: ToGiveUp) -> EndWorkspaceError {
    EndWorkspaceError::ConsentNeeded {
        workspace: at("kp/fix-links"),
        to_give_up: Box::new(to_give_up),
        unfinished: None,
    }
}

/// The same `refusal` of `kp/fix-links` when its removal is unfinished, and goes on at the next start.
fn while_unfinished(refusal: [Output; 1]) -> [Output; 1] {
    refusal.map(|output| match output {
        Output::Answer {
            id,
            answer:
                Answer::Ended(Err(EndWorkspaceError::ConsentNeeded {
                    workspace,
                    to_give_up,
                    ..
                })),
        } => Output::Answer {
            id,
            answer: Answer::Ended(Err(EndWorkspaceError::ConsentNeeded {
                workspace,
                to_give_up,
                unfinished: Some(End::Remove),
            })),
        },
        other => panic!("not refused for what it holds: {other:?}"),
    })
}

/// That the end of `kp/fix-links` is refused because of `work`.
fn refused_for(work: Vec<WorkAt>) -> [Output; 1] {
    [answer(Answer::Ended(Err(needs(ToGiveUp {
        work,
        ..ToGiveUp::default()
    }))))]
}

fn removes(path: &str, if_work_is_lost: IfWorkIsLost) -> WorktreeToRemove {
    WorktreeToRemove {
        path: path.into(),
        if_work_is_lost,
        named: BTreeSet::new(),
        merged_at: None,
    }
}

fn work_read(hub: &mut Workspaces, work: Vec<WorkAt>) -> Vec<Output> {
    let work = work.into_iter().map(Ok).collect();
    hears(hub, Input::WorkRead { id: ID, work })
}

fn saved(hub: &mut Workspaces) -> Vec<Output> {
    let saved = Ok(());
    hears(hub, Input::Saved { id: ID, saved })
}

fn vacated(hub: &mut Workspaces, vacated: Result<(), VacateError>) -> Vec<Output> {
    hears(hub, Input::Vacated { id: ID, vacated })
}

/// That `kp/fix-links` goes was kept, and what komrade ran there ended.
fn marked_and_vacated(hub: &mut Workspaces) -> Vec<Output> {
    let vacating = saved(hub);
    assert!(
        matches!(
            vacating.as_slice(),
            [Output::Vacate { workspace, premises, .. }]
                if *workspace == at("kp/fix-links") && premises.directory.as_deref() == Some(Path::new(LINKS))
        ),
        "{vacating:?}"
    );
    vacated(hub, Ok(()))
}

fn vacates_links() -> Output {
    vacates(Premises {
        directory: Some(LINKS.into()),
        worktrees: vec![LINKS.into()],
        of_others: vec![],
    })
}

/// Everything ends that komrade runs in `kp/fix-links`, which is at `premises`.
fn vacates(premises: Premises) -> Output {
    Output::Vacate {
        id: ID,
        workspace: at("kp/fix-links"),
        premises,
        may_end: MayEnd::UnlessItWorks {
            agreed: BTreeSet::new(),
        },
        caller: None,
        asked_by: AskedBy::Me,
    }
}

/// What was read of the clone of the platform, which has `branches`, and of the directory of the project.
fn taken(branches: &[&str], entries: &[&str]) -> Input {
    let branches = branches.iter().copied().map(branch).collect();
    Input::TakenRead {
        id: ID,
        taken: Ok(Taken {
            branches: BTreeMap::from([("/git/kp/main".into(), branches)]),
            entries: entries.iter().map(ToString::to_string).collect(),
            ..Taken::default()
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
        .map(|workspace| workspace.parts().address.to_string())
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
                ..Taken::default()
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
            compare: BTreeSet::new(),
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
            if_one_fails: IfOneFails::Keep,
        }]
    );
    assert_eq!(
        keeping,
        [Output::Save {
            id: ID,
            workspace: made.clone(),
        }]
    );
    assert_eq!(done, [answer(Answer::Started(Ok(made))),]);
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
        let making = links(&[PLATFORM], Some(Unfinished::Making));
        let making = changed(making, |it| it.repositories[0].base = base.map(branch));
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
            if_one_fails: IfOneFails::Keep,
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
fn a_worktree_whose_taking_back_was_cut_off_is_not_finished_and_is_made_again() {
    let making = [links(&[PLATFORM], Some(Unfinished::Making))];
    let half_removed = found(LINKS, PLATFORM, "fix/links", WorktreeKind::HalfRemoved);
    let mut hub = hub(&making, vec![half_removed]);

    finish(&mut hub, "kp/fix-links");
    let made = hears(
        &mut hub,
        taken(&["main", "fix/links"], &["main", "fix-links"]),
    );

    let [Output::MakeWorktrees { worktrees, .. }] = made.as_slice() else {
        panic!("it is made again: {made:?}");
    };
    let within = "/git/kp".into();
    assert_eq!(worktrees[0].at_path, AtPath::HalfMade { within });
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
            compare: BTreeSet::new(),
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
    let refused = |on| while_unfinished(refused_for(vec![work_at_links(on, 1)]));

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

const NESTED: &str = "/git/kp/fix-links/.claude/worktrees/one";

/// The worktree of `kp/fix-links` without work, and with a clean repository at [`NESTED`].
fn links_with_nested() -> WorkAt {
    WorkAt {
        nested: vec![nested()],
        ..work_at_links("fix/links", 0)
    }
}

fn nested() -> Nested {
    Nested {
        path: NESTED.into(),
        work: Ok(WorkToLose::default()),
    }
}

/// That the end of `kp/fix-links` is refused because of the repository at [`NESTED`].
fn refused_for_nested() -> [Output; 1] {
    [answer(Answer::Ended(Err(needs(ToGiveUp {
        nested: vec![nested()],
        ..ToGiveUp::default()
    }))))]
}

#[test]
fn a_removal_that_was_cut_off_refuses_when_a_worktree_holds_another_repository_also_when_it_was_forced()
 {
    let read = |if_work_is_lost| {
        let mut hub = hub(
            &[going(if_work_is_lost)],
            vec![links_worktree(PLATFORM, "fix/links")],
        );
        finish(&mut hub, "kp/fix-links");
        let outputs = work_read(&mut hub, vec![links_with_nested()]);
        (hub, outputs)
    };

    let (_, careful) = read(IfWorkIsLost::Refuse);
    let (mut hub, forced) = read(IfWorkIsLost::LoseIt);

    let refused = while_unfinished(refused_for_nested());
    assert_eq!(careful, refused);
    assert_eq!(withdrawn(&mut hub, &forced), refused);
}

#[test]
fn a_nested_repository_goes_only_when_it_is_named_itself() {
    let mut hub = hub(
        &[links(&[PLATFORM], None)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );

    remove_links(&mut hub, to_lose(&[LINKS]));
    let not_named = work_read(&mut hub, vec![links_with_nested()]);
    remove_links(&mut hub, to_lose(&[NESTED, "/git/kp/elsewhere"]));
    work_read(&mut hub, vec![links_with_nested()]);
    let removing = marked_and_vacated(&mut hub);

    assert_eq!(not_named, refused_for_nested());
    let [Output::RemoveWorktrees { worktrees, .. }] = removing.as_slice() else {
        panic!("not removed: {removing:?}");
    };
    assert_eq!(
        *worktrees,
        [WorktreeToRemove {
            named: BTreeSet::from([NESTED.into()]),
            ..removes(LINKS, IfWorkIsLost::Refuse)
        }]
    );
}

#[test]
fn a_nested_repository_is_told_also_when_its_worktree_cannot_be_read() {
    let mut hub = hub(
        &[links(&[PLATFORM], None)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );
    let reason = || "its clone is gone".to_owned();

    remove_links(&mut hub, to_lose(&[LINKS]));
    let error = ReadWorktreeError::NotRead {
        path: LINKS.into(),
        reason: reason(),
        nested: vec![nested()],
        worktrees: BTreeSet::new(),
    };
    let work = vec![Err(error)];
    let refused = hears(&mut hub, Input::WorkRead { id: ID, work });

    let to_give_up = ToGiveUp {
        nested: vec![nested()],
        not_read: vec![Unknown {
            path: LINKS.into(),
            reason: reason(),
        }],
        ..ToGiveUp::default()
    };
    assert_eq!(refused, [answer(Answer::Ended(Err(needs(to_give_up))))]);
}

#[test]
fn no_consent_ends_a_workspace_with_another_one_in_it() {
    let inner = changed(links(&[PLATFORM], None), |it| {
        it.address = at("kp/inner");
        it.directory =
            WorkspaceDir::new(Path::new("fix-links/.claude/worktrees/one")).expect("a directory");
    });
    let mut hub = hub(
        &[links(&[PLATFORM], None), inner],
        vec![links_worktree(PLATFORM, "fix/links")],
    );

    remove_links(&mut hub, to_lose(&[LINKS, NESTED]));
    let refused = work_read(&mut hub, vec![links_with_nested()]);

    assert_eq!(
        refused,
        [answer(Answer::Ended(Err(
            EndWorkspaceError::HoldsWorkspace {
                workspace: at("kp/fix-links"),
                nested: Box::new(at("kp/inner")),
                path: NESTED.into(),
            }
        )))]
    );
}

/// The worktree of `kp/fix-links`, with a folder at [`NESTED`] that was a worktree of `workspace`.
fn links_with_a_folder_of(workspace: &str) -> WorkAt {
    let workspace = at(workspace);
    WorkAt {
        nested: vec![Nested {
            path: NESTED.into(),
            work: Err(NestedNotKnown::IsFolder { workspace }),
        }],
        ..work_at_links("fix/links", 0)
    }
}

#[test]
fn a_folder_of_any_workspace_goes_only_when_it_is_named_and_is_no_workspace_any_more() {
    let inner = changed(links(&[PLATFORM], None), |it| {
        it.address = at("kp/inner");
        it.directory =
            WorkspaceDir::new(Path::new("fix-links/.claude/worktrees/one")).expect("a directory");
    });
    // One workspace has two worktrees in each other only when the disk was changed by hand.
    for of in ["kp/inner", "kp/fix-links"] {
        let mut hub = hub(
            &[links(&[PLATFORM], None), inner.clone()],
            vec![links_worktree(PLATFORM, "fix/links")],
        );
        let read = || vec![links_with_a_folder_of(of)];

        remove_links(&mut hub, to_lose(&[LINKS]));
        let refused = work_read(&mut hub, read());
        remove_links(&mut hub, to_lose(&[NESTED]));
        let marking = work_read(&mut hub, read());

        let needed = needs(ToGiveUp {
            nested: links_with_a_folder_of(of).nested,
            ..ToGiveUp::default()
        });
        assert!(needed.to_string().contains(&format!("`{of}`")), "{needed}");
        assert_eq!(refused, [answer(Answer::Ended(Err(needed)))]);
        assert!(
            matches!(marking.as_slice(), [Output::Save { .. }]),
            "{marking:?}"
        );
    }
}

#[test]
fn an_end_that_goes_on_by_itself_loses_no_folder_of_a_workspace() {
    let mut hub = hub(
        &[going(IfWorkIsLost::LoseIt)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );

    finish(&mut hub, "kp/fix-links");
    let refused = work_read(&mut hub, vec![links_with_a_folder_of("kp/inner")]);

    let [Output::Save { workspace, .. }] = refused.as_slice() else {
        panic!("that work may be lost is taken back: {refused:?}");
    };
    assert_eq!(*workspace, going(IfWorkIsLost::Refuse));
    let refused = saved(&mut hub);
    let needed = [answer(Answer::Ended(Err(needs(ToGiveUp {
        nested: links_with_a_folder_of("kp/inner").nested,
        ..ToGiveUp::default()
    }))))];
    assert_eq!(refused, while_unfinished(needed));
}

/// `docs`, whose directory is at [`NESTED`], is declared next to `kp`, and its workspaces are being read.
fn declares_docs_in_links(hub: &mut Workspaces) {
    let docs = HubProject {
        name: ProjectName::new("docs").expect("a project name"),
        ..kp_in(Some(NESTED))
    };
    hears(
        hub,
        Input::ProjectsStated {
            projects: vec![kp_in(Some("/git/kp")), docs],
            elsewhere: BTreeMap::new(),
        },
    );
}

fn docs_is_loaded() -> Input {
    Input::Loaded {
        project: ProjectName::new("docs").expect("a project name"),
        loaded: Ok(KeptWorkspaces::default()),
    }
}

fn docs_is_not_loaded() -> [Output; 1] {
    let project = ProjectName::new("docs").expect("a project name");
    [answer(Answer::Ended(Err(EndWorkspaceError::NotLoaded {
        project,
    })))]
}

#[test]
fn a_project_that_is_loaded_while_the_worktree_is_read_stops_the_end_too() {
    let mut hub = hub_of_links();
    declares_docs_in_links(&mut hub);

    remove_links(&mut hub, Consent::default());
    hears(&mut hub, docs_is_loaded());
    let read = work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
    let refused = resolved(&mut hub, read, &[]);

    assert_eq!(
        refused,
        docs_is_not_loaded(),
        "nobody looked for its folders"
    );
}

#[test]
fn an_end_that_was_cut_off_waits_for_a_project_that_is_not_loaded_and_still_loses_the_work() {
    let mut hub = hub(
        &[going(IfWorkIsLost::LoseIt)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );
    declares_docs_in_links(&mut hub);
    let read = || vec![work_at_links("fix/links", 2)];

    finish(&mut hub, "kp/fix-links");
    let refused = work_read(&mut hub, read());
    let refused = resolved(&mut hub, refused, &[]);
    let while_it_loads = unfinished(&hub);
    hears(&mut hub, docs_is_loaded());
    let once_it_is = unfinished(&hub);
    finish(&mut hub, "kp/fix-links");
    let goes_on = work_read(&mut hub, read());

    assert_eq!(refused, docs_is_not_loaded());
    assert_eq!(while_it_loads, Vec::<String>::new());
    assert_eq!(once_it_is, ["kp/fix-links"]);
    assert!(
        !matches!(goes_on.as_slice(), [Output::Answer { .. }]),
        "{goes_on:?}"
    );
}

#[test]
fn an_end_that_was_cut_off_waits_no_longer_for_a_project_that_cannot_be_read() {
    let mut hub = hub(
        &[going(IfWorkIsLost::LoseIt)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );
    declares_docs_in_links(&mut hub);
    let read = || vec![work_at_links("fix/links", 2)];
    let error = WorkspaceStoreError {
        reason: "the disk failed".into(),
    };
    finish(&mut hub, "kp/fix-links");
    let waits = work_read(&mut hub, read());
    resolved(&mut hub, waits, &[]);

    let failed = Input::Loaded {
        project: ProjectName::new("docs").expect("a project name"),
        loaded: Err(error),
    };
    hears(&mut hub, failed);
    let once_it_failed = unfinished(&hub);
    finish(&mut hub, "kp/fix-links");
    let refused = work_read(&mut hub, read());
    let gives_up = resolved(&mut hub, refused, &[]);
    let answered = saved(&mut hub);
    hears(&mut hub, docs_is_loaded());

    assert_eq!(once_it_failed, ["kp/fix-links"]);
    let [Output::Save { workspace, .. }] = gives_up.as_slice() else {
        panic!("it is kept that no work is lost any more: {gives_up:?}");
    };
    assert_eq!(*workspace, going(IfWorkIsLost::Refuse));
    assert!(
        matches!(
            answered.as_slice(),
            [Output::Answer {
                answer: Answer::Ended(Err(EndWorkspaceError::Unavailable { .. })),
                ..
            }]
        ),
        "{answered:?}"
    );
    assert_eq!(unfinished(&hub), Vec::<String>::new(), "I am to ask again");
}

#[test]
fn an_end_after_a_git_at_work_goes_on_once_a_project_is_loaded_and_ends_nothing_new() {
    let mut hub = hub(
        &[links(&[PLATFORM], None)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );
    let path = LINKS.into();
    end_that_fails(&mut hub, RemoveWorktreeError::GitAtWork { path });
    hears(&mut hub, Input::SearchDue);
    declares_docs_in_links(&mut hub);

    finish(&mut hub, "kp/fix-links");
    let waits = work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
    let waits = resolved(&mut hub, waits, &[]);
    let while_it_loads = unfinished(&hub);
    hears(&mut hub, docs_is_loaded());
    let once_it_is = unfinished(&hub);
    finish(&mut hub, "kp/fix-links");
    let work = vec![Ok(work_at_links("fix/links", 0))];
    hears_of_occupants(&mut hub, Input::WorkRead { id: ID, work });
    let shell = Occupant {
        id: "shell".into(),
        name: "zsh".into(),
    };
    let occupants = Ok([(shell, AgentIs::NotWorking)].into());
    let stopped = hears(&mut hub, Input::OccupantsOfRead { id: ID, occupants });

    assert_eq!(waits, docs_is_not_loaded());
    assert_eq!(while_it_loads, Vec::<String>::new());
    assert_eq!(once_it_is, ["kp/fix-links"]);
    assert!(
        matches!(
            stopped.as_slice(),
            [Output::Answer {
                answer: Answer::Ended(Err(EndWorkspaceError::Occupied { .. })),
                ..
            }]
        ),
        "{stopped:?}"
    );
}

/// Hands `input` in, after which it is asked who is in `kp/fix-links`.
fn hears_of_occupants(hub: &mut Workspaces, input: Input) {
    let asks = hub.handle(input, now());
    assert!(
        matches!(asks.as_slice(), [Output::ReadOccupantsOf { .. }]),
        "{asks:?}"
    );
}

#[test]
fn a_project_that_is_declared_after_the_look_stops_the_end_until_the_first_file_goes() {
    let is_refused = |outputs: &[Output]| {
        let [Output::Answer { answer, .. }] = outputs else {
            panic!("not refused: {outputs:?}");
        };
        let Answer::Ended(Err(error)) = answer else {
            panic!("not refused: {answer:?}");
        };
        assert!(error.to_string().contains("the project `docs`"), "{error}");
    };
    let declares = |hub: &mut Workspaces| {
        declares_docs_in_links(hub);
        hears(hub, docs_is_loaded());
    };
    let read = || vec![work_at_links("fix/links", 0)];

    let mut while_it_is_read = hub_of_links();
    remove_links(&mut while_it_is_read, Consent::default());
    declares(&mut while_it_is_read);
    is_refused(&work_read(&mut while_it_is_read, read()));

    let mut while_sessions_end = hub_of_links();
    remove_links(&mut while_sessions_end, Consent::default());
    work_read(&mut while_sessions_end, read());
    saved(&mut while_sessions_end);
    declares(&mut while_sessions_end);
    is_refused(&vacated(&mut while_sessions_end, Ok(())));
}

/// A worktree of the repository at [`NESTED`].
const LIB_FIX: &str = "/git/kp/lib-fix";

/// Reads the worktree of `kp/fix-links`, with a repository in it whose worktree is at [`LIB_FIX`], where every path but
/// those of `links` is what it says.
fn reads_a_clone_of_lib_fix(hub: &mut Workspaces, links: &[(&str, &str)]) -> Vec<Output> {
    let at = WorkAt {
        worktrees: BTreeSet::from([LIB_FIX.into()]),
        ..links_with_nested()
    };
    let asks = work_read(hub, vec![at]);
    assert!(
        matches!(asks.as_slice(), [Output::Resolve { .. }]),
        "not asked where they are: {asks:?}"
    );
    resolved(hub, asks, links)
}

/// What comes after `outputs`, once it is said where the paths really are that they ask for: each is what it says, but
/// for those of `links`.
fn resolved(hub: &mut Workspaces, outputs: Vec<Output>, links: &[(&str, &str)]) -> Vec<Output> {
    let [Output::Resolve { paths, .. }] = outputs.as_slice() else {
        return outputs;
    };
    let real = |path: &PathBuf| {
        let mut links = links.iter();
        let real =
            links.find_map(|(from, to)| Some(Path::new(to).join(path.strip_prefix(from).ok()?)));
        (path.clone(), real.unwrap_or_else(|| path.clone()))
    };
    let resolved = paths.iter().map(real).collect();
    hears(hub, Input::PathsResolved { id: ID, resolved })
}

#[test]
fn a_worktree_that_would_lose_its_clone_with_a_workspace_has_to_be_named() {
    let mut hub = hub_of_links();

    remove_links(&mut hub, to_lose(&[LINKS, NESTED]));
    let not_named = reads_a_clone_of_lib_fix(&mut hub, &[]);
    remove_links(&mut hub, to_lose(&[NESTED, LIB_FIX]));
    reads_a_clone_of_lib_fix(&mut hub, &[]);
    let removing = marked_and_vacated(&mut hub);

    let to_give_up = ToGiveUp {
        nested: vec![nested()],
        worktrees: BTreeSet::from([LIB_FIX.into()]),
        ..ToGiveUp::default()
    };
    assert_eq!(not_named, [answer(Answer::Ended(Err(needs(to_give_up))))]);
    let [Output::RemoveWorktrees { worktrees, .. }] = removing.as_slice() else {
        panic!("not removed: {removing:?}");
    };
    assert_eq!(
        *worktrees,
        [WorktreeToRemove {
            named: BTreeSet::from([NESTED.into(), LIB_FIX.into()]),
            ..removes(LINKS, IfWorkIsLost::Refuse)
        }]
    );
}

#[test]
fn no_consent_ends_a_workspace_with_the_clone_of_another_one_in_it() {
    let lib_fix = |directory: &str| {
        changed(links(&[PLATFORM], None), |it| {
            it.address = at("kp/lib-fix");
            it.directory = WorkspaceDir::new(Path::new(directory)).expect("a directory");
        })
    };
    let ends = |directory: &str, real: &[(&str, &str)]| {
        let mut hub = hub(
            &[links(&[PLATFORM], None), lib_fix(directory)],
            vec![links_worktree(PLATFORM, "fix/links")],
        );
        remove_links(&mut hub, to_lose(&[LINKS, NESTED, LIB_FIX]));
        reads_a_clone_of_lib_fix(&mut hub, real)
    };

    let as_it_is_named = ends("lib-fix", &[]);
    let through_a_link = ends("link/lib-fix", &[("/git/kp/link", "/git/kp")]);

    for refused in [as_it_is_named, through_a_link] {
        assert_eq!(
            refused,
            [answer(Answer::Ended(Err(
                EndWorkspaceError::HoldsWorkspace {
                    workspace: at("kp/fix-links"),
                    nested: Box::new(at("kp/lib-fix")),
                    path: LIB_FIX.into(),
                }
            )))]
        );
    }
}

#[test]
fn a_workspace_with_another_repository_in_it_stays_while_a_project_is_not_loaded() {
    let docs = || ProjectName::new("docs").expect("a project name");
    let ends_near = |directory: &str, loaded: Option<Input>, at: WorkAt| {
        let mut hub = hub_of_links();
        let of_docs = HubProject {
            codes: BTreeMap::new(),
            name: docs(),
            ..kp_in(Some(directory))
        };
        let projects = vec![kp_in(Some("/git/kp")), of_docs];
        hears(
            &mut hub,
            Input::ProjectsStated {
                projects,
                elsewhere: BTreeMap::new(),
            },
        );
        if let Some(loaded) = loaded {
            hears(&mut hub, loaded);
        }
        remove_links(&mut hub, to_lose(&[NESTED]));
        let read = work_read(&mut hub, vec![at]);
        resolved(&mut hub, read, &[("/link", LINKS)])
    };
    let ends = |loaded, at| ends_near("/work", loaded, at);
    let error = WorkspaceStoreError {
        reason: "the disk failed".into(),
    };
    let failed = Input::Loaded {
        project: docs(),
        loaded: Err(error.clone()),
    };

    let loading = ends(None, links_with_nested());
    let unavailable = ends(Some(failed), links_with_nested());
    let with_nothing_in_it = ends(None, work_at_links("fix/links", 0));
    // Folders of its workspaces may be in the worktree, and nobody knows their places.
    let in_it = ends_near(NESTED, None, work_at_links("fix/links", 0));
    let around_it = ends_near("/git", None, work_at_links("fix/links", 0));
    let through_a_link = ends_near("/link/docs", None, work_at_links("fix/links", 0));

    let refused = |error| [answer(Answer::Ended(Err(error)))];
    for near in [loading, in_it, around_it, through_a_link] {
        assert_eq!(
            near,
            refused(EndWorkspaceError::NotLoaded { project: docs() })
        );
    }
    assert_eq!(
        unavailable,
        refused(EndWorkspaceError::Unavailable {
            project: docs(),
            error: ProjectUnavailable::NotKept { error },
        })
    );
    assert!(
        matches!(with_nothing_in_it.as_slice(), [Output::Save { .. }]),
        "{with_nothing_in_it:?}"
    );
}

#[test]
fn a_forced_removal_that_failed_is_not_forced_when_it_is_tried_again() {
    let there = || vec![links_worktree(PLATFORM, "fix/links")];
    let mut first = hub(&[links(&[PLATFORM], None)], there());
    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        consent: to_lose(&[LINKS]),
        caller: None,
    };
    hears(
        &mut first,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    work_read(&mut first, vec![work_at_links("fix/links", 1)]);
    marked_and_vacated(&mut first);
    let error = RemoveWorktreeError::NotRemoved {
        path: LINKS.into(),
        reason: "it is locked".into(),
    };
    let failed = vec![error.clone()];
    let failed = hears(
        &mut first,
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
    );
    let answered = withdrawn(&mut first, &failed);

    let kept = first.of_project(&kp()).cloned().collect::<Vec<_>>();
    let mut next = hub(&kept, there());
    finish(&mut next, "kp/fix-links");
    let refused = work_read(&mut next, vec![work_at_links("fix/links", 1)]);

    assert_eq!(
        answered,
        [answer(Answer::Ended(Err(
            EndWorkspaceError::WorktreeLeft {
                workspace: at("kp/fix-links"),
                error: Box::new(error),
                left: vec![LINKS.into()],
            }
        )))]
    );
    let needed = refused_for(vec![work_at_links("fix/links", 1)]);
    assert_eq!(refused, while_unfinished(needed));
}

#[test]
fn a_forced_removal_that_was_cut_off_leaves_what_cannot_be_read() {
    let mut hub = hub(&[going(IfWorkIsLost::LoseIt)], vec![]);
    let error = ReadWorktreeError::NotRead {
        path: LINKS.into(),
        reason: "its clone does not know it".into(),
        nested: Vec::new(),
        worktrees: BTreeSet::new(),
    };

    let reading = finish(&mut hub, "kp/fix-links");
    let work = vec![Err(error)];
    let failed = hears(&mut hub, Input::WorkRead { id: ID, work });
    let left = withdrawn(&mut hub, &failed);

    assert_eq!(
        reading,
        [Output::ReadWork {
            id: ID,
            worktrees: vec![LINKS.into()],
            within: "/git/kp".into(),
            places: [(LINKS.into(), at("kp/fix-links"))].into(),
        }]
    );
    let needed = [answer(Answer::Ended(Err(needs(ToGiveUp {
        not_read: vec![Unknown {
            path: LINKS.into(),
            reason: "its clone does not know it".into(),
        }],
        ..ToGiveUp::default()
    }))))];
    assert_eq!(left, while_unfinished(needed));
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

fn remove_links(hub: &mut Workspaces, consent: Consent) -> Vec<Output> {
    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        consent,
        caller: None,
    };
    hears(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    )
}

fn reason() -> String {
    "`/git/kp` is empty, so its disk may be missing".into()
}

/// That nothing was found of `kp/fix-links` at `paths`.
fn nothing_found(paths: &[&str]) -> EndWorkspaceError {
    let not_found = |path: &&str| Unknown {
        path: path.into(),
        reason: reason(),
    };
    needs(ToGiveUp {
        not_found: paths.iter().map(not_found).collect(),
        ..ToGiveUp::default()
    })
}

/// Nothing is found at `paths`, where work was looked for.
fn work_not_found(hub: &mut Workspaces, paths: &[&str]) -> Vec<Output> {
    let not_found = |path: &&str| {
        Err(ReadWorktreeError::NothingFound {
            path: path.into(),
            reason: reason(),
        })
    };
    let work = paths.iter().map(not_found).collect();
    hears(hub, Input::WorkRead { id: ID, work })
}

fn to_forget(paths: &[&str]) -> Consent {
    Consent {
        forget: paths.iter().map(Into::into).collect(),
        ..Consent::default()
    }
}

fn to_lose(paths: &[&str]) -> Consent {
    Consent {
        lose_work: paths.iter().map(Into::into).collect(),
        ..Consent::default()
    }
}

/// Every worktree that was to be removed is, but where nothing is found at `not_found`.
fn worktrees_removed(hub: &mut Workspaces, not_found: &[&str]) -> Vec<Output> {
    let not_found = not_found
        .iter()
        .map(|path| RemoveWorktreeError::NothingFound {
            path: path.into(),
            reason: reason(),
        });
    let failed = not_found.collect();
    hears(
        hub,
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
    )
}

fn forgotten(hub: &mut Workspaces) -> Vec<Output> {
    let forgotten = Ok(());
    hears(hub, Input::Forgotten { id: ID, forgotten })
}

/// The places that the workspace, which ended with the last of `outputs`, was not found at.
fn unseen(outputs: &[Output]) -> Vec<&Path> {
    match outputs.last() {
        Some(Output::Answer {
            answer: Answer::EndedNoting { nothing_at, .. },
            ..
        }) => nothing_at.iter().map(PathBuf::as_path).collect(),
        other => panic!("not ended unseen: {other:?}"),
    }
}

#[test]
fn a_removal_that_finds_nothing_and_no_proof_ends_only_when_i_agree_to_forget() {
    let mut hub = starts(&[going(IfWorkIsLost::LoseIt)]);
    search_that_finds_it_empty(&mut hub);
    let by_itself = unfinished(&hub);

    remove_links(&mut hub, Consent::default());
    let outputs = work_not_found(&mut hub, &[LINKS]);
    let refused = withdrawn(&mut hub, &outputs);
    remove_links(&mut hub, to_forget(&["/git/kp/other"]));
    let of_another = work_not_found(&mut hub, &[LINKS]);

    remove_links(&mut hub, to_forget(&[LINKS]));
    work_not_found(&mut hub, &[LINKS]);
    let removing = marked_and_vacated(&mut hub);
    worktrees_removed(&mut hub, &[]);
    let ended = forgotten(&mut hub);

    assert_eq!(by_itself, [""; 0], "nothing is tried by itself");
    let needed = [answer(Answer::Ended(Err(nothing_found(&[LINKS]))))];
    assert_eq!(refused, while_unfinished(needed));
    assert_eq!(of_another, refused, "it was agreed to for that place alone");
    assert!(
        matches!(removing.as_slice(), [Output::RemoveWorktrees { worktrees, .. }] if worktrees.is_empty()),
        "{removing:?}"
    );
    assert_eq!(unseen(&ended), [Path::new(LINKS)]);
    assert_eq!(hub.of_project(&kp()).count(), 0);
}

#[test]
fn what_i_agreed_to_forget_and_is_there_again_stays() {
    let mut hub = starts(&[links(&[PLATFORM], None)]);
    search_that_finds_it_empty(&mut hub);
    remove_links(&mut hub, Consent::default());
    work_not_found(&mut hub, &[LINKS]);

    // Its disk is back.
    remove_links(&mut hub, to_forget(&[LINKS]));
    let with_work = work_read(&mut hub, vec![work_at_links("fix/links", 1)]);
    remove_links(&mut hub, to_forget(&[LINKS]));
    let without = work_read(&mut hub, vec![work_at_links("fix/links", 0)]);

    assert_eq!(with_work, refused_for(vec![work_at_links("fix/links", 1)]));
    assert_eq!(
        without,
        [answer(Answer::Ended(Err(EndWorkspaceError::FoundAgain {
            workspace: at("kp/fix-links"),
            path: LINKS.into(),
        })))]
    );
    let kept: Vec<_> = hub.of_project(&kp()).cloned().collect();
    assert_eq!(kept, [links(&[PLATFORM], None)]);
}

#[test]
fn a_clean_worktree_with_no_branch_and_no_known_repository_is_there_again_too() {
    let mut hub = starts(&[links(&[PLATFORM], None)]);
    search_that_finds_it_empty(&mut hub);
    let detached = WorkAt {
        repository: None,
        branch: None,
        ..work_at_links("fix/links", 0)
    };

    remove_links(&mut hub, to_forget(&[LINKS]));
    let refused = work_read(&mut hub, vec![detached]);

    assert_eq!(
        refused,
        [answer(Answer::Ended(Err(EndWorkspaceError::FoundAgain {
            workspace: at("kp/fix-links"),
            path: LINKS.into(),
        })))]
    );
}

#[test]
fn every_worktree_that_is_not_found_is_said() {
    let (platform, docs) = ("/git/kp/fix-links/platform", "/git/kp/fix-links/docs");
    let mut hub = starts(&[links(&[PLATFORM, DOCS], None)]);
    search_that_finds_it_empty(&mut hub);

    remove_links(&mut hub, Consent::default());
    let refused = work_not_found(&mut hub, &[platform, docs]);
    remove_links(&mut hub, to_lose(&[platform, docs]));
    let not_forgotten = work_not_found(&mut hub, &[platform, docs]);
    remove_links(&mut hub, to_forget(&[platform, docs]));
    work_not_found(&mut hub, &[platform, docs]);
    marked_and_vacated(&mut hub);
    worktrees_removed(&mut hub, &[]);
    let ended = forgotten(&mut hub);

    let error = nothing_found(&[platform, docs]);
    let said = error.to_string();
    assert!(said.contains(platform) && said.contains(docs), "{said}");
    assert_eq!(refused, [answer(Answer::Ended(Err(error)))]);
    assert_eq!(not_forgotten, refused);
    assert_eq!(unseen(&ended), [Path::new(docs), Path::new(platform)]);
}

const TWO: [&str; 2] = ["/git/kp/fix-links/platform", "/git/kp/fix-links/docs"];

/// The hub of `kp/fix-links` on the platform and the docs, whose worktrees are at [`TWO`].
fn hub_of_two() -> Workspaces {
    let [platform, docs] = TWO;
    let there = vec![
        found(platform, PLATFORM, "fix/links", WorktreeKind::Linked),
        found(docs, DOCS, "fix/links", WorktreeKind::Linked),
    ];
    hub(&[links(&[PLATFORM, DOCS], None)], there)
}

fn work_at(path: &str, uncommitted: usize) -> WorkAt {
    WorkAt {
        path: path.into(),
        is_there: true,
        repository: None,
        ..work_at_links("fix/links", uncommitted)
    }
}

/// Nothing is found at the platform, and the docs hold work.
fn platform_missing(hub: &mut Workspaces) -> Vec<Output> {
    let [platform, docs] = TWO;
    let work = vec![
        Err(ReadWorktreeError::NothingFound {
            path: platform.into(),
            reason: reason(),
        }),
        Ok(work_at(docs, 2)),
    ];
    hears(hub, Input::WorkRead { id: ID, work })
}

#[test]
fn work_that_i_was_not_told_of_stops_the_end_before_anything_goes() {
    let [platform, docs] = TWO;
    let mut hub = hub_of_two();

    remove_links(&mut hub, Consent::default());
    let told = platform_missing(&mut hub);
    // The disk of the platform is back.
    let refused = [
        to_lose(&[docs]),
        Consent {
            forget: BTreeSet::from([platform.into()]),
            ..to_lose(&[docs])
        },
    ]
    .map(|consent| {
        remove_links(&mut hub, consent);
        work_read(&mut hub, vec![work_at(platform, 1), work_at(docs, 2)])
    });

    let to_give_up = ToGiveUp {
        work: vec![work_at(docs, 2)],
        not_found: vec![Unknown {
            path: platform.into(),
            reason: reason(),
        }],
        ..ToGiveUp::default()
    };
    assert_eq!(
        told,
        [answer(Answer::Ended(Err(needs(to_give_up))))],
        "both at once"
    );
    let both = refused_for(vec![work_at(platform, 1), work_at(docs, 2)]);
    assert_eq!(refused, [both.to_vec(), both.to_vec()]);
    let kept: Vec<_> = hub.of_project(&kp()).cloned().collect();
    assert_eq!(kept, [links(&[PLATFORM, DOCS], None)]);
}

#[test]
fn the_consents_to_forget_one_and_to_lose_the_work_of_another_end_a_workspace_together() {
    let [platform, docs] = TWO;
    let mut hub = hub_of_two();

    remove_links(
        &mut hub,
        Consent {
            forget: BTreeSet::from([platform.into()]),
            ..to_lose(&[docs])
        },
    );
    let marking = platform_missing(&mut hub);
    let removing = marked_and_vacated(&mut hub);
    worktrees_removed(&mut hub, &[]);
    let ended = forgotten(&mut hub);

    // Were it kept that work may be lost, the platform would lose its own when this is cut off and its disk is back.
    assert!(
        matches!(
            marking.as_slice(),
            [Output::Save { workspace, .. }] if workspace.parts().unfinished == ending(IfWorkIsLost::Refuse)
        ),
        "{marking:?}"
    );
    assert_eq!(
        removing,
        [Output::RemoveWorktrees {
            id: ID,
            worktrees: vec![removes(docs, IfWorkIsLost::LoseIt)],
            within: "/git/kp".into(),
            directory_above: Some("/git/kp/fix-links".into()),
        }]
    );
    assert_eq!(unseen(&ended), [Path::new(platform)]);
    assert_eq!(hub.of_project(&kp()).count(), 0);
}

#[test]
fn a_worktree_whose_work_i_did_not_agree_to_lose_goes_only_as_long_as_it_has_none() {
    let [platform, docs] = TWO;
    let mut hub = hub_of_two();

    remove_links(&mut hub, to_lose(&[docs]));
    let marking = work_read(&mut hub, vec![work_at(platform, 0), work_at(docs, 2)]);
    let removing = marked_and_vacated(&mut hub);

    assert!(
        matches!(
            marking.as_slice(),
            [Output::Save { workspace, .. }] if workspace.parts().unfinished == ending(IfWorkIsLost::Refuse)
        ),
        "{marking:?}"
    );
    assert!(
        matches!(
            removing.as_slice(),
            [Output::RemoveWorktrees { worktrees, .. }] if *worktrees == [
                removes(platform, IfWorkIsLost::Refuse),
                removes(docs, IfWorkIsLost::LoseIt),
            ]
        ),
        "{removing:?}"
    );
}

#[test]
fn one_worktree_that_cannot_go_keeps_the_others() {
    let [platform, docs] = TWO;
    let mut hub = hub_of_two();

    remove_links(&mut hub, to_lose(&[platform, docs]));
    let work = vec![
        Ok(work_at(platform, 1)),
        Err(ReadWorktreeError::Stays {
            path: docs.into(),
            reason: "somebody locked it".into(),
        }),
    ];
    let left = hears(&mut hub, Input::WorkRead { id: ID, work });

    assert_eq!(
        left,
        [answer(Answer::Ended(Err(
            EndWorkspaceError::WorktreeLeft {
                workspace: at("kp/fix-links"),
                error: Box::new(RemoveWorktreeError::NotRemoved {
                    path: docs.into(),
                    reason: "somebody locked it".into(),
                }),
                left: vec![],
            }
        )))]
    );
    let kept: Vec<_> = hub.of_project(&kp()).cloned().collect();
    assert_eq!(kept, [links(&[PLATFORM, DOCS], None)]);
}

#[test]
fn what_cannot_be_read_goes_only_when_i_agree_to_lose_it() {
    let mut hub = hub(
        &[links(&[PLATFORM], None)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );
    let not_read = || Input::WorkRead {
        id: ID,
        work: vec![Err(ReadWorktreeError::NotRead {
            path: LINKS.into(),
            reason: "its clone is gone".into(),
            nested: Vec::new(),
            worktrees: BTreeSet::new(),
        })],
    };

    remove_links(&mut hub, to_forget(&[LINKS]));
    let refused = hears(&mut hub, not_read());
    remove_links(&mut hub, to_lose(&[LINKS]));
    let goes_on = hears(&mut hub, not_read());

    let to_give_up = ToGiveUp {
        not_read: vec![Unknown {
            path: LINKS.into(),
            reason: "its clone is gone".into(),
        }],
        ..ToGiveUp::default()
    };
    assert_eq!(refused, [answer(Answer::Ended(Err(needs(to_give_up))))]);
    assert!(
        matches!(goes_on.as_slice(), [Output::Save { .. }]),
        "{goes_on:?}"
    );
}

#[test]
fn archiving_forgets_what_is_not_found_too() {
    let mut hub = starts(&[links(&[PLATFORM], None)]);
    search_that_finds_it_empty(&mut hub);

    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Archive,
        consent: to_forget(&[LINKS]),
        caller: None,
    };
    hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    work_not_found(&mut hub, &[LINKS]);
    marked_and_vacated(&mut hub);
    worktrees_removed(&mut hub, &[]);
    let ended = saved(&mut hub);

    assert_eq!(unseen(&ended), [Path::new(LINKS)]);
    let kept: Vec<_> = hub.of_project(&kp()).collect();
    assert_eq!(kept[0].parts().archived_at, Some(now()));
    assert_eq!(kept[0].parts().unfinished, None);
}

#[test]
fn a_worktree_that_lost_its_git_is_forgotten_once_i_agree_and_is_never_removed() {
    let [platform, docs] = TWO;
    let work = || {
        let platform = platform.into();
        vec![
            Err(ReadWorktreeError::WithoutGit { path: platform }),
            Ok(work_at(docs, 0)),
        ]
    };
    let mut hub = hub_of_two();

    remove_links(&mut hub, to_lose(&[platform, docs]));
    let refused = hears(
        &mut hub,
        Input::WorkRead {
            id: ID,
            work: work(),
        },
    );
    remove_links(&mut hub, to_forget(&[platform]));
    let read = work();
    hears(&mut hub, Input::WorkRead { id: ID, work: read });
    let removing = marked_and_vacated(&mut hub);
    worktrees_removed(&mut hub, &[]);
    let ended = forgotten(&mut hub);

    let error = needs(ToGiveUp {
        without_git: [platform.into()].into(),
        ..ToGiveUp::default()
    });
    let said = error.to_string();
    assert!(
        said.contains(platform) && said.contains("they stay"),
        "{said}"
    );
    assert_eq!(refused, [answer(Answer::Ended(Err(error)))]);
    let [Output::RemoveWorktrees { worktrees, .. }] = removing.as_slice() else {
        panic!("the other one goes: {removing:?}");
    };
    let paths: Vec<_> = worktrees.iter().map(|it| it.path.as_path()).collect();
    assert_eq!(paths, [Path::new(docs)]);
    let Some(Output::Answer {
        answer: Answer::EndedNoting { files_at, .. },
        ..
    }) = ended.last()
    else {
        panic!("it says where the files stay: {ended:?}");
    };
    assert_eq!(*files_at, [platform.into()].into());
}

#[test]
fn a_worktree_that_loses_its_git_while_the_workspace_ends_is_asked_about() {
    let [platform, docs] = TWO;
    let mut hub = hub_of_two();
    remove_links(&mut hub, Consent::default());
    let work = vec![Ok(work_at(platform, 0)), Ok(work_at(docs, 0))];
    hears(&mut hub, Input::WorkRead { id: ID, work });
    marked_and_vacated(&mut hub);

    let failed = vec![RemoveWorktreeError::WithoutGit {
        path: platform.into(),
    }];
    let removed = Input::WorktreesRemoved {
        id: ID,
        failed,
        left: None,
    };
    let refused = hears(&mut hub, removed);

    let Some(Output::Answer {
        answer: Answer::Ended(Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. })),
        ..
    }) = refused.last()
    else {
        panic!("it asks: {refused:?}");
    };
    assert_eq!(to_give_up.without_git, [platform.into()].into());
}

#[test]
fn an_adopted_clone_is_forgotten_while_its_project_is_empty_and_refused_once_it_is_back() {
    let clone = || vec![found(LINKS, PLATFORM, "fix/links", WorktreeKind::Clone)];
    let mut hub = hub(&[links(&[PLATFORM], None)], clone());
    let is_clone = |outputs: &[Output]| {
        matches!(
            outputs,
            [Output::Answer {
                answer: Answer::Ended(Err(EndWorkspaceError::IsClone { .. })),
                ..
            }]
        )
    };

    let there = remove_links(&mut hub, to_forget(&[LINKS]));
    search_that_finds_it_empty(&mut hub);
    let mut back = hub.clone();
    search(&mut back, clone());
    let refused = remove_links(&mut back, to_forget(&[LINKS]));
    remove_links(&mut hub, to_forget(&[LINKS]));
    work_not_found(&mut hub, &[LINKS]);
    marked_and_vacated(&mut hub);
    worktrees_removed(&mut hub, &[]);
    let ended = forgotten(&mut hub);

    assert!(is_clone(&there), "{there:?}");
    assert!(is_clone(&refused), "{refused:?}");
    assert_eq!(unseen(&ended), [Path::new(LINKS)]);
}

#[test]
fn nothing_ends_while_the_directory_of_the_project_cannot_be_read() {
    let mut hub = starts(&[links(&[PLATFORM], None)]);
    let gone = "No such file or directory".to_owned();
    let checkouts = FoundCheckouts {
        unreadable: BTreeMap::from([("/git/kp".into(), gone.clone())]),
        ..FoundCheckouts::default()
    };
    let directory = "/git/kp".into();
    hears(
        &mut hub,
        Input::Found {
            directory,
            checkouts,
        },
    );
    let refused = [answer(Answer::Ended(Err(EndWorkspaceError::Unavailable {
        project: kp(),
        error: ProjectUnavailable::NotSearched {
            path: "/git/kp".into(),
            reason: gone,
        },
    })))];

    for consent in [Consent::default(), to_forget(&[LINKS]), to_lose(&[LINKS])] {
        assert_eq!(remove_links(&mut hub, consent), refused);
    }
    assert_eq!(hub.of_project(&kp()).count(), 1);
}

#[test]
fn a_forced_removal_that_was_cut_off_is_not_my_word_that_what_is_missing_is_gone() {
    let mut hub = hub(&[going(IfWorkIsLost::LoseIt)], vec![]);
    finish(&mut hub, "kp/fix-links");
    work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
    marked_and_vacated(&mut hub);

    let failed = vec![RemoveWorktreeError::NothingFound {
        path: LINKS.into(),
        reason: "its clone may be elsewhere".into(),
    }];
    let outputs = hears(
        &mut hub,
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
    );
    let left = withdrawn(&mut hub, &outputs);

    let not_found = vec![Unknown {
        path: LINKS.into(),
        reason: "its clone may be elsewhere".into(),
    }];
    let needed = [answer(Answer::Ended(Err(needs(ToGiveUp {
        not_found,
        ..ToGiveUp::default()
    }))))];
    assert_eq!(left, while_unfinished(needed));
    assert_eq!(hub.of_project(&kp()).count(), 1);
}

/// `kp` is asked for a workspace on the platform, which it names.
fn start(hub: &mut Workspaces) -> Vec<Output> {
    let projects = vec![HubProject {
        codes: BTreeMap::new(),
        repositories: BTreeSet::from([PLATFORM.parse().expect("a repository")]),
        ..kp_in(Some("/git/kp"))
    }];
    hears(
        hub,
        Input::ProjectsStated {
            projects,
            elsewhere: BTreeMap::new(),
        },
    );
    let request = Request::Start(StartWorkspace {
        project: kp(),
        folders: vec![],
        prompt: "fix inbox".into(),
        name: None,
        branch: None,
        repositories: vec![repository(PLATFORM)],
        base: None,
        parent: None,
        placement: Placement::Anywhere,
    });
    hears(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    )
}

/// What a search answers that finds `worktrees` in the directory of `kp`, or nothing at all.
fn looked(hub: &mut Workspaces, worktrees: Vec<FoundWorktree>) -> Vec<Output> {
    let is_empty = worktrees.is_empty();
    let checkouts = FoundCheckouts {
        worktrees,
        empty: is_empty.then(|| "/git/kp".into()).into_iter().collect(),
        ..FoundCheckouts::default()
    };
    let directory = "/git/kp".into();
    hears(
        hub,
        Input::Found {
            directory,
            checkouts,
        },
    )
}

fn search_of_kp() -> [Output; 1] {
    [Output::Search {
        directory: "/git/kp".into(),
        projects: vec!["/git/kp".into()],
    }]
}

fn emptied() -> [Output; 1] {
    not_started(StartWorkspaceError::Unavailable {
        project: kp(),
        error: ProjectUnavailable::Emptied {
            path: "/git/kp".into(),
        },
    })
}

#[test]
fn nothing_is_made_in_a_project_that_is_empty_and_had_something() {
    let making = links(&[PLATFORM], Some(Unfinished::Making));
    let cut_off = starts(std::slice::from_ref(&making));
    let mut with_a_retired_name = Workspaces::new(laptop(), BranchNaming::default());
    let projects = vec![kp_in(Some("/git/kp"))];
    hears(
        &mut with_a_retired_name,
        Input::ProjectsStated {
            projects,
            elsewhere: BTreeMap::new(),
        },
    );
    let loaded = Ok(KeptWorkspaces {
        workspaces: vec![],
        retired: BTreeSet::from([at("kp/fix-links")]),
        ..KeptWorkspaces::default()
    });
    let project = kp();
    hears(&mut with_a_retired_name, Input::Loaded { project, loaded });

    for mut hub in [cut_off, with_a_retired_name, hub(&[], vec![])] {
        search_that_finds_it_empty(&mut hub);
        assert_eq!(unfinished(&hub), [""; 0]);
        assert_eq!(start(&mut hub), search_of_kp(), "it may be back");
        assert_eq!(looked(&mut hub, vec![]), emptied());

        start(&mut hub);
        let goes_on = looked(&mut hub, clones());
        assert!(
            matches!(goes_on.as_slice(), [Output::ReadTaken { .. }]),
            "{goes_on:?}"
        );
    }

    let mut fresh = starts(&[]);
    search_that_finds_it_empty(&mut fresh);
    let started = start(&mut fresh);
    assert!(
        matches!(started.as_slice(), [Output::Clone { .. }]),
        "{started:?}"
    );
}

#[test]
fn a_clone_is_made_only_after_a_look_whether_the_disk_is_still_there() {
    let docs = || vec![found("/git/kp/docs", DOCS, "main", WorktreeKind::Clone)];
    let mut hub = starts(&[]);
    looked(&mut hub, docs());

    let looks = start(&mut hub);
    let mut gone = hub.clone();
    let cloning = looked(&mut hub, docs());
    let refused = looked(&mut gone, vec![]);

    assert_eq!(looks, search_of_kp());
    assert!(
        matches!(cloning.as_slice(), [Output::Clone { .. }]),
        "{cloning:?}"
    );
    assert_eq!(refused, emptied());
}

#[test]
fn a_project_that_komrade_emptied_itself_goes_on() {
    let mut hub = starts(&[links(&[PLATFORM], None)]);
    looked(&mut hub, vec![links_worktree(PLATFORM, "fix/links")]);
    remove_links(&mut hub, Consent::default());
    work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
    marked_and_vacated(&mut hub);
    worktrees_removed(&mut hub, &[]);
    forgotten(&mut hub);
    search_that_finds_it_empty(&mut hub);

    let started = start(&mut hub);

    assert!(
        matches!(started.as_slice(), [Output::Clone { .. }]),
        "{started:?}"
    );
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
            places: [(LINKS.into(), at("kp/fix-links"))].into(),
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
        let kept = hub.of_project(&kp()).cloned().collect::<Vec<_>>();
        let request = Request::End {
            workspace: at("kp/fix-links"),
            how: End::Remove,
            consent: to_lose(&[LINKS]),
            caller: None,
        };
        hears(
            &mut hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request,
            },
        );
        work_read(&mut hub, vec![]);
        let vacating = saved(&mut hub);
        let removing = vacated(&mut hub, Ok(()));

        // What is in the way is somebody else's, and so is what runs in it.
        let nothing_of_it = Premises {
            of_others: vec![LINKS.into()],
            ..Premises::default()
        };
        assert_eq!(vacating, [vacates(nothing_of_it)]);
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
                ..Taken::default()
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
            if_one_fails: IfOneFails::Keep,
        }]
    );
}

#[test]
fn whoever_ends_a_workspace_from_inside_is_known_when_it_is_vacated() {
    let caller = Caller {
        terminal: "kp/fix-links/claude".into(),
        lobby: Lobby {
            command: "komrade session pick".into(),
            directory: "/home/me".into(),
        },
    };
    let mut hub = hub_of_links();
    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        consent: Consent::default(),
        caller: Some(caller.clone()),
    };

    hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
    let vacating = saved(&mut hub);

    let [Output::Vacate { caller: told, .. }] = vacating.as_slice() else {
        panic!("not vacated: {vacating:?}");
    };
    assert_eq!(*told, Some(caller));
}

#[test]
fn the_worktree_that_stays_and_those_after_it_are_told() {
    let [platform, docs] = TWO;
    for (stays, not_removed) in [(platform, vec![platform, docs]), (docs, vec![docs])] {
        let mut hub = hub_of_two();
        remove_links(&mut hub, Consent::default());
        work_read(&mut hub, vec![work_at(platform, 0), work_at(docs, 0)]);
        marked_and_vacated(&mut hub);

        let error = RemoveWorktreeError::NotRemoved {
            path: stays.into(),
            reason: "it is locked".into(),
        };
        let failed = vec![error.clone()];
        let answered = hears(
            &mut hub,
            Input::WorktreesRemoved {
                id: ID,
                failed,
                left: None,
            },
        );

        assert_eq!(
            answered,
            [answer(Answer::Ended(Err(
                EndWorkspaceError::WorktreeLeft {
                    workspace: at("kp/fix-links"),
                    error: Box::new(error),
                    left: not_removed.into_iter().map(PathBuf::from).collect(),
                }
            )))]
        );
    }
}

#[test]
fn a_removal_that_was_cut_off_before_its_record_went_ends_with_that() {
    let mut hub = hub(&[going(IfWorkIsLost::LoseIt)], vec![]);

    finish(&mut hub, "kp/fix-links");
    work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
    marked_and_vacated(&mut hub);
    let failed = vec![];
    let forgets = hears(
        &mut hub,
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
    );
    let forgotten = Ok(());
    hears(&mut hub, Input::Forgotten { id: ID, forgotten });

    assert_eq!(
        forgets,
        [Output::Forget {
            id: ID,
            workspace: at("kp/fix-links"),
        }]
    );
    assert_eq!(hub.of_project(&kp()).count(), 0);
    assert_eq!(
        finish(&mut hub, "kp/fix-links"),
        [answer(Answer::NothingToFinish {
            workspace: at("kp/fix-links")
        })]
    );
}

#[test]
fn an_archive_is_finished_when_it_was_cut_off_and_left_alone_when_it_ended() {
    let archived = |unfinished| {
        changed(links(&[PLATFORM], unfinished), |it| {
            it.archived_at = Some(now())
        })
    };
    let there = || vec![links_worktree(PLATFORM, "fix/links")];
    let ended = hub(&[archived(None)], there());
    let mut cut_off = hub(&[archived(ending(IfWorkIsLost::LoseIt))], there());

    finish(&mut cut_off, "kp/fix-links");
    work_read(&mut cut_off, vec![work_at_links("fix/links", 1)]);
    let removing = marked_and_vacated(&mut cut_off);
    let failed = vec![];
    let keeping = hears(
        &mut cut_off,
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
    );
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
            worktrees: vec![removes(LINKS, IfWorkIsLost::LoseIt)],
            within: "/git/kp".into(),
            directory_above: None,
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
                asked_by: AskedBy::Me,
            }),
            answer(Answer::Ended(Ok(archived(None)))),
        ]
    );
}

#[test]
fn what_was_cut_off_is_listed_once_its_directory_was_searched_and_until_it_was_tried() {
    let making = links(&[PLATFORM], Some(Unfinished::Making));
    let authz = changed(making.clone(), |it| {
        it.address = at("kp/authz");
        it.directory = WorkspaceDir::new(Path::new("authz")).expect("a directory");
    });
    let before = unfinished(&starts(std::slice::from_ref(&making)));
    let mut hub = hub(&[making, authz], vec![]);
    let error = MakeWorktreeError::NotMade {
        path: LINKS.into(),
        reason: "the disk is full".into(),
    };

    let both = unfinished(&hub);
    finish(&mut hub, "kp/fix-links");
    hears(&mut hub, taken(&["main"], &["main"]));
    let error = WorktreesNotMade {
        error,
        left: vec![],
        directory: None,
    };
    let made = Err(error.clone());
    let failed = hears(&mut hub, Input::WorktreesMade { id: ID, made });
    let other = finish(&mut hub, "kp/authz");

    assert_eq!(before, Vec::<String>::new());
    assert_eq!(both, ["kp/authz", "kp/fix-links"]);
    assert_eq!(
        failed,
        not_started(StartWorkspaceError::NotMade {
            workspace: at("kp/fix-links"),
            error: Box::new(error),
        })
    );
    assert!(
        matches!(other.as_slice(), [Output::ReadTaken { .. }]),
        "{other:?}"
    );
    assert_eq!(unfinished(&hub), Vec::<String>::new());
}

/// A hub that was to finish `kp/fix-links`, which was not made because of `error`.
fn hub_that_did_not_finish(error: MakeWorktreeError) -> Workspaces {
    let mut hub = hub(&[links(&[PLATFORM], Some(Unfinished::Making))], vec![]);
    finish(&mut hub, "kp/fix-links");
    hears(&mut hub, taken(&["main"], &["main"]));
    let left = vec![];
    let made = Err(WorktreesNotMade {
        error,
        left,
        directory: None,
    });
    hears(&mut hub, Input::WorktreesMade { id: ID, made });
    hub
}

#[test]
fn what_git_was_still_at_work_on_is_finished_when_the_next_search_is_due() {
    let path = LINKS.into();
    let mut hub = hub_that_did_not_finish(MakeWorktreeError::GitAtWork { path });
    assert_eq!(unfinished(&hub), Vec::<String>::new());

    hears(&mut hub, Input::SearchDue);

    assert_eq!(unfinished(&hub), ["kp/fix-links"]);
    let again = finish(&mut hub, "kp/fix-links");
    assert!(
        matches!(again.as_slice(), [Output::ReadTaken { .. }]),
        "{again:?}"
    );
    hears(&mut hub, Input::SearchDue);
    assert_eq!(unfinished(&hub), Vec::<String>::new(), "it is being tried");
}

/// Has `kp/fix-links` removed, whose worktree is not removed because of `error`.
fn end_that_fails(hub: &mut Workspaces, error: RemoveWorktreeError) {
    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        consent: Consent::default(),
        caller: None,
    };
    hears(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    work_read(hub, vec![work_at_links("fix/links", 0)]);
    marked_and_vacated(hub);
    let failed = vec![error];
    let answered = hears(
        hub,
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
    );
    assert!(
        matches!(
            answered.as_slice(),
            [Output::Answer {
                answer: Answer::Ended(Err(EndWorkspaceError::WorktreeLeft { .. })),
                ..
            }]
        ),
        "{answered:?}"
    );
}

#[test]
fn an_end_that_met_a_git_at_work_goes_on_when_the_next_search_is_due_and_loses_no_work() {
    let path: PathBuf = LINKS.into();
    let mut hub = hub_that_did_not_finish(MakeWorktreeError::GitAtWork { path: path.clone() });
    end_that_fails(&mut hub, RemoveWorktreeError::GitAtWork { path });
    assert_eq!(unfinished(&hub), Vec::<String>::new());

    hears(&mut hub, Input::SearchDue);

    assert_eq!(unfinished(&hub), ["kp/fix-links"]);
    finish(&mut hub, "kp/fix-links");
    let refused = work_read(&mut hub, vec![work_at_links("fix/links", 1)]);
    let needed = refused_for(vec![work_at_links("fix/links", 1)]);
    assert_eq!(refused, while_unfinished(needed));
    hears(&mut hub, Input::SearchDue);
    assert_eq!(unfinished(&hub), Vec::<String>::new(), "I am to agree");
}

#[test]
fn an_end_that_a_search_goes_on_with_asks_about_a_worktree_that_lost_its_git() {
    let path: PathBuf = LINKS.into();
    let mut hub = hub(
        &[links(&[PLATFORM], None)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );
    end_that_fails(
        &mut hub,
        RemoveWorktreeError::GitAtWork { path: path.clone() },
    );
    hears(&mut hub, Input::SearchDue);
    finish(&mut hub, "kp/fix-links");

    let work = vec![Err(ReadWorktreeError::WithoutGit { path: path.clone() })];
    let asks = hears(&mut hub, Input::WorkRead { id: ID, work });

    let needed = needs(ToGiveUp {
        without_git: [path].into(),
        ..ToGiveUp::default()
    });
    assert_eq!(asks, while_unfinished([answer(Answer::Ended(Err(needed)))]));
    hears(&mut hub, Input::SearchDue);
    assert_eq!(unfinished(&hub), Vec::<String>::new(), "I am to agree");
}

/// `kp/fix-links` as its end is tried again by a search, up to the question what runs there.
fn end_that_a_search_goes_on_with() -> Workspaces {
    let path: PathBuf = LINKS.into();
    let mut hub = hub(
        &[links(&[PLATFORM], None)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );
    end_that_fails(&mut hub, RemoveWorktreeError::GitAtWork { path });
    hears(&mut hub, Input::SearchDue);
    assert_eq!(unfinished(&hub), ["kp/fix-links"]);
    finish(&mut hub, "kp/fix-links");
    let work = vec![Ok(work_at_links("fix/links", 0))];
    let asks = hub.handle(Input::WorkRead { id: ID, work }, now());
    assert!(
        matches!(asks.as_slice(), [Output::ReadOccupantsOf { .. }]),
        "{asks:?}"
    );
    hub
}

#[test]
fn a_session_that_i_opened_since_stops_an_end_that_a_search_goes_on_with() {
    let shell = Occupant {
        id: "shell".into(),
        name: "zsh".into(),
    };
    let not_known = ReadOccupantsError {
        reason: "tmux did not answer".into(),
    };
    for occupants in [
        Ok([(shell.clone(), AgentIs::NotWorking)].into()),
        Ok([(shell, AgentIs::NotKnown)].into()),
        Err(not_known),
    ] {
        let mut hub = end_that_a_search_goes_on_with();

        let stopped = hears(&mut hub, Input::OccupantsOfRead { id: ID, occupants });

        assert!(
            matches!(
                stopped.as_slice(),
                [Output::Answer {
                    answer: Answer::Ended(Err(EndWorkspaceError::Occupied { .. }
                        | EndWorkspaceError::OccupantsNotRead { .. })),
                    ..
                }]
            ),
            "{stopped:?}"
        );
        hears(&mut hub, Input::SearchDue);
        assert_eq!(unfinished(&hub), Vec::<String>::new(), "I am to say");
    }
}

#[test]
fn a_session_that_opens_as_a_search_goes_on_with_an_end_stops_it_too() {
    let mut hub = end_that_a_search_goes_on_with();
    let occupants = Ok(BTreeMap::new());
    hears(&mut hub, Input::OccupantsOfRead { id: ID, occupants });

    let vacating = saved(&mut hub);

    assert!(
        matches!(
            vacating.as_slice(),
            [Output::Vacate {
                may_end: MayEnd::NothingNew,
                ..
            }]
        ),
        "{vacating:?}"
    );
    let shell = Occupant {
        id: "shell".into(),
        name: "zsh".into(),
    };
    let came = VacateError::came_since(&[shell].into());
    let stopped = vacated(&mut hub, Err(came.clone()));
    let workspace = at("kp/fix-links");
    let error = EndWorkspaceError::Occupied {
        workspace,
        error: came,
    };
    assert_eq!(stopped, [answer(Answer::Ended(Err(error)))]);
}

#[test]
fn an_end_that_failed_for_another_reason_is_not_tried_again_by_a_search() {
    let path: PathBuf = LINKS.into();
    let mut hub = hub_that_did_not_finish(MakeWorktreeError::GitAtWork { path: path.clone() });
    let reason = "it is locked".into();
    end_that_fails(&mut hub, RemoveWorktreeError::NotRemoved { path, reason });

    hears(&mut hub, Input::SearchDue);

    assert_eq!(unfinished(&hub), Vec::<String>::new());
}

#[test]
fn what_failed_for_another_reason_waits_for_the_next_daemon() {
    let mut hub = hub_that_did_not_finish(MakeWorktreeError::NotMade {
        path: LINKS.into(),
        reason: "the disk is full".into(),
    });

    hears(&mut hub, Input::SearchDue);

    assert_eq!(unfinished(&hub), Vec::<String>::new());
}

#[test]
fn a_request_that_comes_before_the_search_leaves_what_was_cut_off_to_be_finished_as_it_was_asked_for()
 {
    let forced = going(IfWorkIsLost::LoseIt);
    let refused = [answer(Answer::Ended(Err(EndWorkspaceError::NotLoaded {
        project: kp(),
    })))];

    for request in [
        Request::End {
            workspace: at("kp/fix-links"),
            how: End::Archive,
            consent: Consent::default(),
            caller: None,
        },
        Request::Finish {
            workspace: at("kp/fix-links"),
        },
    ] {
        let mut hub = starts(std::slice::from_ref(&forced));
        let early = hears(
            &mut hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request,
            },
        );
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
    let projects = vec![kp_in(None)];
    hears(
        &mut hub,
        Input::ProjectsStated {
            projects,
            elsewhere: BTreeMap::new(),
        },
    );

    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        consent: Consent::default(),
        caller: None,
    };
    let refused = hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );

    assert_eq!(
        refused,
        [answer(Answer::Ended(Err(EndWorkspaceError::NoDirectory {
            project: kp(),
        })))]
    );
    assert_eq!(unfinished(&hub), ["kp/fix-links"]);
    assert_eq!(hub.of_project(&kp()).collect::<Vec<_>>(), [&forced]);
}

#[test]
fn a_project_that_comes_back_has_nothing_tried_a_second_time() {
    let making = links(&[PLATFORM], Some(Unfinished::Making));
    let mut hub = hub(
        std::slice::from_ref(&making),
        vec![links_worktree(DOCS, "main")],
    );

    finish(&mut hub, "kp/fix-links");
    hears(
        &mut hub,
        Input::ProjectsStated {
            projects: vec![],
            elsewhere: BTreeMap::new(),
        },
    );
    declare(&mut hub, std::slice::from_ref(&making));
    search(&mut hub, vec![links_worktree(DOCS, "main")]);

    assert_eq!(unfinished(&hub), Vec::<String>::new());
    let listed = hub.listed(&making);
    assert!(listed.not_finished.is_some(), "{listed:?}");
}

fn occupied() -> VacateError {
    VacateError::NotAllEnded {
        reason: "the terminal `kp/fix-links/claude` did not end".into(),
    }
}

#[test]
fn nothing_goes_before_what_runs_in_the_workspace_ended() {
    let there = || vec![links_worktree(PLATFORM, "fix/links")];
    let mut hub = hub(&[links(&[PLATFORM], None)], there());

    remove_links(&mut hub, to_lose(&[LINKS]));
    let marking = work_read(&mut hub, vec![work_at_links("fix/links", 1)]);
    let vacating = saved(&mut hub);
    let left = vacated(&mut hub, Err(occupied()));
    let refused = withdrawn(&mut hub, &left);
    remove_links(&mut hub, to_lose(&[LINKS]));
    work_read(&mut hub, vec![work_at_links("fix/links", 1)]);
    let again = marked_and_vacated(&mut hub);

    assert!(
        matches!(marking.as_slice(), [Output::Save { .. }]),
        "{marking:?}"
    );
    assert_eq!(vacating, [vacates_links()]);
    assert_eq!(
        refused,
        [answer(Answer::Ended(Err(EndWorkspaceError::Occupied {
            workspace: at("kp/fix-links"),
            error: occupied(),
        })))]
    );
    assert_eq!(
        again,
        [Output::RemoveWorktrees {
            id: ID,
            worktrees: vec![removes(LINKS, IfWorkIsLost::LoseIt)],
            within: "/git/kp".into(),
            directory_above: None,
        }]
    );
}

/// What the end of `kp/fix-links`, kept as `before`, comes to when I agreed to lose its work and nothing of it ended
/// because of `error`: what is kept then, and the answer.
fn ended_nothing(before: &Workspace, error: VacateError) -> (Workspaces, Workspace, Vec<Output>) {
    let there = vec![links_worktree(PLATFORM, "fix/links")];
    let mut hub = hub(std::slice::from_ref(before), there);
    remove_links(&mut hub, to_lose(&[LINKS]));
    work_read(&mut hub, vec![work_at_links("fix/links", 1)]);
    assert_eq!(saved(&mut hub), [vacates_links()]);
    let taken_back = vacated(&mut hub, Err(error));
    let [Output::Save { workspace, .. }] = taken_back.as_slice() else {
        panic!("what was kept is not taken back: {taken_back:?}");
    };
    let kept = workspace.clone();
    let answered = saved(&mut hub);
    (hub, kept, answered)
}

fn nothing_ended() -> VacateError {
    VacateError::NothingEnded {
        reason: "the terminals could not be listed".into(),
    }
}

fn held_back() -> VacateError {
    let claude = Occupant {
        id: "claude".into(),
        name: "claude".into(),
    };
    VacateError::HeldBack {
        working: [claude].into(),
    }
}

/// What the end of `kp/fix-links` needs when [`held_back`], next to the work that I agreed to lose.
fn needs_the_agent_too() -> EndWorkspaceError {
    let VacateError::HeldBack { working } = held_back() else {
        unreachable!("an agent holds it back");
    };
    needs(ToGiveUp {
        work: vec![work_at_links("fix/links", 1)],
        working,
        ..ToGiveUp::default()
    })
}

fn held_back_with_work() -> Output {
    answer(Answer::Ended(Err(needs_the_agent_too())))
}

/// The disk is full while `kp/fix-links` is saved.
fn not_saved(hub: &mut Workspaces) -> Vec<Output> {
    let saved = Err(disk_is_full());
    hears(hub, Input::Saved { id: ID, saved })
}

fn disk_is_full() -> WorkspaceStoreError {
    WorkspaceStoreError {
        reason: "the disk is full".into(),
    }
}

/// That the end of `kp/fix-links` was `refused`, and that the disk still says that it goes.
fn not_taken_back(refused: EndWorkspaceError) -> [Output; 1] {
    [answer(Answer::Ended(Err(
        EndWorkspaceError::NotTakenBack {
            workspace: at("kp/fix-links"),
            error: Box::new(refused),
            reason: disk_is_full().reason,
        },
    )))]
}

#[test]
fn an_end_of_which_nothing_ended_leaves_the_workspace_as_it_was_also_for_the_next_daemon() {
    for unfinished_before in [None, Some(Unfinished::Making)] {
        let before = links(&[PLATFORM], unfinished_before);
        for error in [nothing_ended(), held_back()] {
            let (hub, kept, _) = ended_nothing(&before, error);

            assert_eq!(kept, before);
            assert_eq!(hub.of_project(&kp()).collect::<Vec<_>>(), [&before]);
        }
    }
    let (_, kept, answered) = ended_nothing(&links(&[PLATFORM], None), nothing_ended());
    let next = hub(&[kept], vec![links_worktree(PLATFORM, "fix/links")]);

    assert_eq!(unfinished(&next), Vec::<String>::new());
    assert_eq!(
        answered,
        [answer(Answer::Ended(Err(EndWorkspaceError::Occupied {
            workspace: at("kp/fix-links"),
            error: nothing_ended(),
        })))]
    );
}

#[test]
fn an_agent_that_holds_back_the_end_itself_is_told_with_everything_else_that_i_have_to_agree_to() {
    let (mut hub, _, answered) = ended_nothing(&links(&[PLATFORM], None), held_back());
    let consent = Consent {
        end_sessions: ["claude".into()].into(),
        ..to_lose(&[LINKS])
    };
    remove_links(&mut hub, consent);
    let again = work_read(&mut hub, vec![work_at_links("fix/links", 1)]);

    assert_eq!(answered, [held_back_with_work()]);
    assert!(
        matches!(again.as_slice(), [Output::Save { .. }]),
        "{again:?}"
    );
}

#[test]
fn an_end_that_was_unfinished_stays_so_when_nothing_ended_and_loses_no_work_by_itself() {
    for if_work_is_lost in [IfWorkIsLost::Refuse, IfWorkIsLost::LoseIt] {
        let (_, kept, answered) = ended_nothing(&going(if_work_is_lost), held_back());
        let next = hub(
            std::slice::from_ref(&kept),
            vec![links_worktree(PLATFORM, "fix/links")],
        );

        assert_eq!(kept, going(IfWorkIsLost::Refuse));
        assert_eq!(unfinished(&next), ["kp/fix-links"]);
        assert_eq!(answered, while_unfinished([held_back_with_work()]));
    }
}

#[test]
fn an_end_that_could_not_be_taken_back_is_said_and_is_listed_as_unfinished() {
    let there = vec![links_worktree(PLATFORM, "fix/links")];
    let mut hub = hub(&[links(&[PLATFORM], None)], there);
    remove_links(&mut hub, to_lose(&[LINKS]));
    work_read(&mut hub, vec![work_at_links("fix/links", 1)]);
    saved(&mut hub);
    vacated(&mut hub, Err(held_back()));
    let answered = not_saved(&mut hub);

    assert_eq!(answered, not_taken_back(needs_the_agent_too()));
    let kept = hub.of_project(&kp()).next().expect("it is there");
    assert_eq!(*kept, going(IfWorkIsLost::Refuse));
    let listed = hub.listed(kept).not_finished.expect("why is said");
    assert!(listed.contains("the disk is full"), "{listed}");
}

#[test]
fn an_end_that_may_still_lose_work_does_not_promise_that_it_loses_none() {
    let there = vec![links_worktree(PLATFORM, "fix/links")];
    let mut hub = hub(&[links(&[PLATFORM], None)], there);
    remove_links(&mut hub, to_lose(&[LINKS]));
    work_read(&mut hub, vec![work_at_links("fix/links", 1)]);
    saved(&mut hub);
    vacated(&mut hub, Err(occupied()));

    let answered = not_saved(&mut hub);

    let occupied = EndWorkspaceError::Occupied {
        workspace: at("kp/fix-links"),
        error: occupied(),
    };
    assert!(occupied.to_string().contains("unless work would be lost"));
    assert_eq!(answered, not_taken_back(occupied));
    let [
        Output::Answer {
            answer: Answer::Ended(Err(error)),
            ..
        },
    ] = answered.as_slice()
    else {
        panic!("it is refused: {answered:?}");
    };
    assert_eq!(
        error.to_string(),
        "not everything that komrade runs in the workspace `kp/fix-links` ended: the terminal \
         `kp/fix-links/claude` did not end. The next start of the daemon may go on with the end of the workspace \
         `kp/fix-links`, and lose the work that was agreed to, because that could not be taken back: the disk is full"
    );
}

#[test]
fn what_could_not_be_taken_back_is_taken_back_by_the_next_refusal() {
    let before = links(&[PLATFORM], None);
    let puts_right = [Output::Save {
        id: ID,
        workspace: before.clone(),
    }];
    let work = || vec![work_at_links("fix/links", 1)];
    let not_yet_right = || {
        let there = vec![links_worktree(PLATFORM, "fix/links")];
        let mut hub = hub(std::slice::from_ref(&before), there);
        remove_links(&mut hub, to_lose(&[LINKS]));
        work_read(&mut hub, work());
        saved(&mut hub);
        vacated(&mut hub, Err(held_back()));
        not_saved(&mut hub);
        hub
    };

    // One that comes before the end is kept again.
    let mut early = not_yet_right();
    remove_links(&mut early, Consent::default());
    assert_eq!(work_read(&mut early, work()), puts_right);
    assert_eq!(saved(&mut early), refused_for(work()));

    // One that comes after, in the first try that the disk has room for.
    let mut late = not_yet_right();
    remove_links(&mut late, to_lose(&[LINKS]));
    work_read(&mut late, work());
    saved(&mut late);
    assert_eq!(vacated(&mut late, Err(held_back())), puts_right);
    assert_eq!(saved(&mut late), [held_back_with_work()]);

    for hub in [early, late] {
        assert_eq!(hub.of_project(&kp()).collect::<Vec<_>>(), [&before]);
    }
}

#[test]
fn that_work_may_be_lost_no_more_is_said_and_tried_again_when_the_disk_does_not_take_it() {
    let forced = going(IfWorkIsLost::LoseIt);
    let mut hub = hub(&[forced], vec![links_worktree(PLATFORM, "fix/links")]);
    let work = || vec![work_at_links("something/new", 1)];

    finish(&mut hub, "kp/fix-links");
    let withdraws = work_read(&mut hub, work());
    let answered = not_saved(&mut hub);
    remove_links(&mut hub, Consent::default());
    let again = work_read(&mut hub, work());

    assert!(
        matches!(withdraws.as_slice(), [Output::Save { .. }]),
        "{withdraws:?}"
    );
    let refused = needs(ToGiveUp {
        work: work(),
        ..ToGiveUp::default()
    });
    assert_eq!(answered, not_taken_back(refused));
    let needed = while_unfinished(refused_for(work()));
    assert_eq!(withdrawn(&mut hub, &again), needed);
    // It is right on the disk now, so nothing is saved once more.
    remove_links(&mut hub, Consent::default());
    assert_eq!(work_read(&mut hub, work()), needed);
}

#[test]
fn an_end_that_was_cut_off_once_it_was_kept_ends_what_runs_there_before_the_worktrees_go() {
    let archiving = changed(links(&[PLATFORM], ending(IfWorkIsLost::Refuse)), |it| {
        it.archived_at = Some(now())
    });
    for kept in [going(IfWorkIsLost::Refuse), archiving] {
        let mut hub = hub(&[kept], vec![links_worktree(PLATFORM, "fix/links")]);

        finish(&mut hub, "kp/fix-links");
        work_read(&mut hub, vec![work_at_links("fix/links", 0)]);
        let removing = marked_and_vacated(&mut hub);

        assert!(
            matches!(removing.as_slice(), [Output::RemoveWorktrees { .. }]),
            "{removing:?}"
        );
    }
}

#[test]
fn an_end_that_was_cut_off_is_not_my_word_that_an_agent_may_be_cut_off() {
    let mut hub = hub(
        &[going(IfWorkIsLost::Refuse)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );
    let claude = Occupant {
        id: "claude".into(),
        name: "claude".into(),
    };

    finish(&mut hub, "kp/fix-links");
    let work = vec![Ok(work_at_links("fix/links", 0))];
    hub.handle(Input::WorkRead { id: ID, work }, now());
    let there = Input::OccupantsOfRead {
        id: ID,
        occupants: Ok([(claude.clone(), AgentIs::Working)].into()),
    };
    let refused = hears(&mut hub, there);

    let to_give_up = ToGiveUp {
        working: [claude].into(),
        ..ToGiveUp::default()
    };
    let needed = [answer(Answer::Ended(Err(needs(to_give_up))))];
    assert_eq!(refused, while_unfinished(needed));
}

#[test]
fn the_checkout_of_somebody_else_in_a_workspace_of_several_repositories_is_none_of_its_premises() {
    let making = links(&[PLATFORM, DOCS], Some(Unfinished::Making));
    let [platform, docs] = ["platform", "docs"].map(|name| Path::new(LINKS).join(name));
    // A worktree of a repository that it does not touch is where that of the docs was to be made.
    let in_the_way = found(
        docs.to_str().expect("text"),
        "github.com/acme/other",
        "main",
        WorktreeKind::Linked,
    );
    let mut hub = hub(&[making], vec![in_the_way]);

    let request = Request::End {
        workspace: at("kp/fix-links"),
        how: End::Remove,
        consent: Consent::default(),
        caller: None,
    };
    hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    let of_the_platform = work_at(platform.to_str().expect("text"), 0);
    work_read(&mut hub, vec![of_the_platform]);
    let vacating = saved(&mut hub);

    assert_eq!(
        vacating,
        [vacates(Premises {
            directory: Some(LINKS.into()),
            worktrees: vec![platform],
            of_others: vec![docs],
        })]
    );
}

const MERGED: &str = "1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f";

/// The worktree at `path` of a workspace on `fix/links`, at [`MERGED`], with two commits that are on no remote and
/// `uncommitted` files.
fn with_commits(path: &str, of: &str, uncommitted: usize) -> WorkAt {
    WorkAt {
        path: path.into(),
        repository: Some(repository(of)),
        head: Some(HeadAt {
            commit: MERGED.into(),
            unpushed: 2,
        }),
        work: WorkToLose {
            uncommitted,
            unpushed: 2,
            only_tagged: 0,
        },
        ..work_at_links("fix/links", 0)
    }
}

fn asks(paths: &[(&str, &str)]) -> Output {
    let branches = paths.iter().map(|(path, of)| {
        let branch = BranchAt {
            repository: repository(of),
            branch: branch("fix/links"),
            commit: MERGED.into(),
        };
        (path.into(), branch)
    });
    Output::AskMerged {
        id: ID,
        branches: branches.collect(),
    }
}

fn told(hub: &mut Workspaces, merged: &[(&str, MergedAt)]) -> Vec<Output> {
    let merged = merged.iter().cloned();
    let merged = merged.map(|(path, merged)| (path.into(), merged)).collect();
    hears(hub, Input::MergedTold { id: ID, merged })
}

/// What the forge says of `fix/links` on the platform when it knows no merge.
fn not_merged() -> MergedAt {
    MergedAt::NotMerged {
        repository: repository(PLATFORM),
        branch: branch("fix/links"),
    }
}

fn hub_of_links() -> Workspaces {
    hub(
        &[links(&[PLATFORM], None)],
        vec![links_worktree(PLATFORM, "fix/links")],
    )
}

#[test]
fn commits_that_were_merged_are_no_work_and_the_answer_says_what_they_were_merged_as() {
    let mut hub = hub_of_links();

    remove_links(&mut hub, Consent::default());
    let asking = work_read(&mut hub, vec![with_commits(LINKS, PLATFORM, 0)]);
    let merged = MergedAt::Merged { pull_request: 12 };
    told(&mut hub, &[(LINKS, merged)]);
    let removing = marked_and_vacated(&mut hub);
    worktrees_removed(&mut hub, &[]);
    let ended = forgotten(&mut hub);

    assert_eq!(asking, [asks(&[(LINKS, PLATFORM)])]);
    let [Output::RemoveWorktrees { worktrees, .. }] = removing.as_slice() else {
        panic!("not removed: {removing:?}");
    };
    // The commit is looked at again there, and nothing else may be lost.
    let expected = WorktreeToRemove {
        merged_at: Some(MERGED.into()),
        ..removes(LINKS, IfWorkIsLost::Refuse)
    };
    assert_eq!(*worktrees, [expected]);
    let Some(Output::Answer {
        answer: Answer::EndedNoting {
            nothing_at, merged, ..
        },
        ..
    }) = ended.last()
    else {
        panic!("not ended with what was merged: {ended:?}");
    };
    assert!(nothing_at.is_empty());
    assert_eq!(*merged, BTreeMap::from([(LINKS.into(), 12)]));
}

#[test]
fn commits_that_are_not_known_to_be_merged_refuse_and_it_is_said_why() {
    let not_answered = MergedAt::NotAnswered {
        reason: "the forge cannot be reached".into(),
    };
    for (merged, why) in [
        (
            not_merged(),
            "no pull request of the branch `fix/links` in `github.com/acme/platform` was merged at the commit",
        ),
        (
            not_answered,
            "whether it was merged could not be asked: the forge cannot be reached",
        ),
        (
            MergedAt::NoForge,
            "whether it was merged is not known: its repository is on no forge that komrade asks",
        ),
    ] {
        let mut hub = hub_of_links();
        remove_links(&mut hub, Consent::default());
        work_read(&mut hub, vec![with_commits(LINKS, PLATFORM, 0)]);

        let refused = told(&mut hub, &[(LINKS, merged.clone())]);

        let error = needs(ToGiveUp {
            work: vec![with_commits(LINKS, PLATFORM, 0)],
            merged: BTreeMap::from([(LINKS.into(), merged)]),
            ..ToGiveUp::default()
        });
        assert!(error.to_string().contains(why), "{error}");
        assert_eq!(refused, [answer(Answer::Ended(Err(error)))]);
    }
}

#[test]
fn a_merge_covers_the_commits_of_the_worktree_and_nothing_else() {
    let nested_too = WorkAt {
        nested: vec![nested()],
        ..with_commits(LINKS, PLATFORM, 1)
    };
    let mut hub = hub_of_links();
    remove_links(&mut hub, Consent::default());
    work_read(&mut hub, vec![nested_too]);

    let merged = MergedAt::Merged { pull_request: 12 };
    let refused = told(&mut hub, &[(LINKS, merged.clone())]);

    let left = WorkAt {
        work: WorkToLose {
            uncommitted: 1,
            unpushed: 0,
            only_tagged: 0,
        },
        ..with_commits(LINKS, PLATFORM, 1)
    };
    let to_give_up = ToGiveUp {
        work: vec![left],
        merged: BTreeMap::from([(LINKS.into(), merged)]),
        nested: vec![nested()],
        ..ToGiveUp::default()
    };
    assert_eq!(refused, [answer(Answer::Ended(Err(needs(to_give_up))))]);
}

#[test]
fn every_worktree_is_asked_about_at_once_and_only_the_one_that_was_not_merged_refuses() {
    let [docs, platform] = ["/git/kp/fix-links/docs", "/git/kp/fix-links/platform"];
    let mut hub = hub(
        &[links(&[DOCS, PLATFORM], None)],
        vec![
            found(docs, DOCS, "fix/links", WorktreeKind::Linked),
            found(platform, PLATFORM, "fix/links", WorktreeKind::Linked),
        ],
    );
    let read = || {
        vec![
            with_commits(docs, DOCS, 0),
            with_commits(platform, PLATFORM, 0),
        ]
    };

    remove_links(&mut hub, Consent::default());
    let asking = work_read(&mut hub, read());
    let merged = (docs, MergedAt::Merged { pull_request: 7 });
    let refused = told(&mut hub, &[merged.clone(), (platform, not_merged())]);
    remove_links(&mut hub, to_lose(&[platform]));
    let asking_again = work_read(&mut hub, read());
    let marking = told(&mut hub, &[merged]);

    assert_eq!(asking, [asks(&[(docs, DOCS), (platform, PLATFORM)])]);
    let to_give_up = ToGiveUp {
        work: vec![with_commits(platform, PLATFORM, 0)],
        merged: BTreeMap::from([(platform.into(), not_merged())]),
        ..ToGiveUp::default()
    };
    assert_eq!(refused, [answer(Answer::Ended(Err(needs(to_give_up))))]);
    // What I agreed to lose is not asked about.
    assert_eq!(asking_again, [asks(&[(docs, DOCS)])]);
    assert!(
        matches!(marking.as_slice(), [Output::Save { .. }]),
        "{marking:?}"
    );
}

#[test]
fn nothing_is_asked_when_no_commit_is_in_the_way_or_nobody_can_say() {
    let refused_with = |at: WorkAt| {
        let mut hub = hub_of_links();
        remove_links(&mut hub, Consent::default());
        let outputs = work_read(&mut hub, vec![at]);
        match outputs.as_slice() {
            [
                Output::Answer {
                    answer: Answer::Ended(Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. })),
                    ..
                },
            ] => to_give_up.merged.get(Path::new(LINKS)).cloned(),
            other => panic!("not refused at once: {other:?}"),
        }
    };

    let of_a_submodule = WorkAt {
        head: Some(HeadAt {
            commit: MERGED.into(),
            unpushed: 0,
        }),
        ..with_commits(LINKS, PLATFORM, 0)
    };
    let detached = WorkAt {
        branch: None,
        ..with_commits(LINKS, PLATFORM, 0)
    };
    let without_origin = WorkAt {
        repository: None,
        ..with_commits(LINKS, PLATFORM, 0)
    };

    assert_eq!(refused_with(of_a_submodule), None);
    let reason = "no branch is checked out".into();
    assert_eq!(
        refused_with(detached),
        Some(MergedAt::NotAnswered { reason })
    );
    let reason = "its clone has no `origin` that names a repository".into();
    assert_eq!(
        refused_with(without_origin),
        Some(MergedAt::NotAnswered { reason })
    );
}

#[test]
fn a_commit_since_the_look_keeps_the_worktree_and_the_next_try_asks_again() {
    let mut hub = hub_of_links();
    remove_links(&mut hub, Consent::default());
    work_read(&mut hub, vec![with_commits(LINKS, PLATFORM, 0)]);
    let merged = MergedAt::Merged { pull_request: 12 };
    told(&mut hub, &[(LINKS, merged)]);
    marked_and_vacated(&mut hub);

    let error = RemoveWorktreeError::WorkWouldBeLost {
        path: LINKS.into(),
        work: with_commits(LINKS, PLATFORM, 0).work,
    };
    let failed = vec![error.clone()];
    let refused = hears(
        &mut hub,
        Input::WorktreesRemoved {
            id: ID,
            failed,
            left: None,
        },
    );
    remove_links(&mut hub, Consent::default());
    let asking = work_read(&mut hub, vec![with_commits(LINKS, PLATFORM, 0)]);

    assert_eq!(
        refused,
        [answer(Answer::Ended(Err(
            EndWorkspaceError::WorktreeLeft {
                workspace: at("kp/fix-links"),
                error: Box::new(error),
                left: vec![LINKS.into()],
            }
        )))]
    );
    assert_eq!(asking, [asks(&[(LINKS, PLATFORM)])]);
}

#[test]
fn a_removal_of_a_merged_branch_that_was_cut_off_asks_again_and_goes_on() {
    let mut hub = hub(
        &[going(IfWorkIsLost::Refuse)],
        vec![links_worktree(PLATFORM, "fix/links")],
    );

    finish(&mut hub, "kp/fix-links");
    let asking = work_read(&mut hub, vec![with_commits(LINKS, PLATFORM, 0)]);
    let merged = MergedAt::Merged { pull_request: 12 };
    told(&mut hub, &[(LINKS, merged)]);
    let removing = marked_and_vacated(&mut hub);

    assert_eq!(asking, [asks(&[(LINKS, PLATFORM)])]);
    let [Output::RemoveWorktrees { worktrees, .. }] = removing.as_slice() else {
        panic!("not removed: {removing:?}");
    };
    let expected = WorktreeToRemove {
        merged_at: Some(MERGED.into()),
        ..removes(LINKS, IfWorkIsLost::Refuse)
    };
    assert_eq!(*worktrees, [expected]);
}
