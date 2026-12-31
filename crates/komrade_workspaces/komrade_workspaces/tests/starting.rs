//! Starting a workspace, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::DateTime;
use komrade_kernel::{
    Address, AskedBy, BranchName, FolderName, MachineName, NamedRepository, ProjectName, RemoteUrl,
    Repository, WorkspaceAddress, WorkspaceName,
};
use komrade_workspaces::{
    Answer, AskForge, AtPath, BranchIn, BranchNaming, BranchStart, BranchesToStartFrom, Consent,
    End, FoundBareClone, FoundCheckouts, FoundTitles, FoundWorktree, HubProject, IfOneFails,
    IfWorkIsLost, Input, KeptWorkspaces, Layout, LeftBehind, LeftInError, ListBranches,
    MakeCloneError, MakeWorktreeError, Output, Placed, Placement, Proposal, Proposals,
    ProposeWorkspace, RemoveWorktreeError, Request, RequestId, Standing, StartOn, StartWorkspace,
    StartWorkspaceError, TakeBackError, Taken, Unfinished, WorkAt, WorkToLose, Workspace,
    WorkspaceDir, WorkspaceRepository, WorkspaceStoreError, WorkspaceTitle, Workspaces,
    WorkspacesEvent, WorktreeKind, WorktreeToMake, WorktreeToRemove, WorktreesNotMade,
};
use komrade_workspaces_conformance::{a_workspace, changed};

const PLATFORM: &str = "github.com/acme/platform";
const DOCS: &str = "github.com/acme/docs";
const ID: RequestId = RequestId::new(1);

/// What follows from `input`, but for the tree, which `tests/tree.rs` looks at. A search that a start waits for finds
/// what is known already.
fn hears(hub: &mut Workspaces, input: Input) -> Vec<Output> {
    let now = DateTime::from_timestamp(1_900_000_000, 0).expect("a moment");
    let is_start = matches!(&input, Input::Asked { .. });
    let mut outputs = hub.handle(input, now);
    outputs.retain(|output| !matches!(output, Output::Emit(WorkspacesEvent::TreeStated { .. })));
    match outputs.as_slice() {
        // Nothing runs in any workspace.
        [Output::ReadOccupantsOf { id, .. }] => {
            let id = *id;
            let occupants = Ok(BTreeMap::new());
            hears(hub, Input::OccupantsOfRead { id, occupants })
        }
        [Output::Search { directory, .. }] if is_start => {
            let worktrees = hub.discovered().map(|found| found.worktree);
            let checkouts = FoundCheckouts {
                worktrees: worktrees
                    .filter(|it| it.path.starts_with(directory))
                    .collect(),
                ..FoundCheckouts::default()
            };
            let directory = directory.clone();
            hears(
                hub,
                Input::Found {
                    directory,
                    checkouts,
                },
            )
        }
        // No forge has anything here.
        [Output::FindTitles { id, .. }] => {
            let (id, found) = (*id, FoundTitles::default());
            hears(hub, Input::TitlesFound { id, found })
        }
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

fn clone(path: &str, of: &str) -> FoundWorktree {
    FoundWorktree {
        path: path.into(),
        origin: Some(RemoteUrl::ssh(&repository(of))),
        branch: Some(branch("main")),
        kind: WorktreeKind::Clone,
    }
}

#[test]
fn clones_whose_origin_names_no_repository_are_named_when_there_is_no_other() {
    let without = FoundWorktree {
        origin: None,
        ..clone("/git/kp/notes", PLATFORM)
    };
    let said = refused(&mut hub(vec![], &[], vec![without]), asking("fix inbox")).to_string();
    assert!(said.contains("`/git/kp/notes`"), "{said}");
    assert!(said.contains("`origin`"), "{said}");
}

#[test]
fn a_bare_clone_without_an_origin_is_named_as_any_other() {
    let mut hub = hub(vec![], &[], vec![]);
    let path = PathBuf::from("/git/kp/notes.git");
    let checkouts = FoundCheckouts {
        bare_clones: vec![FoundBareClone {
            path: path.clone(),
            origin: None,
        }],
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
    assert_eq!(
        refused(&mut hub, asking("fix inbox")),
        StartWorkspaceError::NoOrigin {
            project: kp(),
            clones: vec![path],
        }
    );
}

/// A workspace that is kept, on `carries` of the platform.
fn kept(address: &str, directory: &str, carries: &[&str]) -> Workspace {
    a_workspace(address, |it| {
        it.directory = WorkspaceDir::new(Path::new(directory)).expect("a directory");
        it.title = WorkspaceTitle::new("kept").expect("a title");
        it.repositories = vec![WorkspaceRepository {
            repository: repository(PLATFORM),
            branches: carries.iter().copied().map(branch).collect(),
            base: None,
        }];
        it.placed_at = DateTime::from_timestamp(1_900_000_000, 0);
    })
}

/// The hub of `kp`, at `/git/kp`, on a machine that found `worktrees`.
fn hub(workspaces: Vec<Workspace>, retired: &[&str], worktrees: Vec<FoundWorktree>) -> Workspaces {
    let mut hub = Workspaces::new(laptop(), BranchNaming::default());
    hears(
        &mut hub,
        Input::ProjectsStated {
            elsewhere: BTreeMap::new(),
            projects: vec![HubProject {
                codes: BTreeMap::new(),
                name: kp(),
                aliases: BTreeSet::new(),
                directory: Some("/git/kp".into()),
                repositories: BTreeSet::new(),
                default_repositories: BTreeSet::new(),
            }],
        },
    );
    hears(
        &mut hub,
        Input::Loaded {
            project: kp(),
            loaded: Ok(KeptWorkspaces {
                workspaces,
                retired: retired.iter().copied().map(at).collect(),
                ..KeptWorkspaces::default()
            }),
        },
    );
    hears(
        &mut hub,
        Input::Found {
            directory: "/git/kp".into(),
            checkouts: FoundCheckouts {
                worktrees,
                ..FoundCheckouts::default()
            },
        },
    );
    hub
}

/// The hub of `kp` with the clone `main` of the platform, and nothing else.
fn hub_with_a_clone() -> Workspaces {
    hub(vec![], &[], vec![clone("/git/kp/main", PLATFORM)])
}

fn asking(prompt: &str) -> StartWorkspace {
    StartWorkspace {
        project: kp(),
        folders: vec![],
        prompt: prompt.into(),
        name: None,
        branch: None,
        repositories: vec![],
        base: None,
        parent: None,
        placement: Placement::Anywhere,
    }
}

fn ask(hub: &mut Workspaces, asked: StartWorkspace) -> Vec<Output> {
    hears(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request: Request::Start(asked),
        },
    )
}

/// Each clone with its branches, and what is in the directory.
fn taken(clones: &[(&str, &[&str])], entries: &[&str]) -> Input {
    Input::TakenRead {
        id: ID,
        taken: Ok(names_taken(clones, entries)),
    }
}

fn names_taken(clones: &[(&str, &[&str])], entries: &[&str]) -> Taken {
    Taken {
        branches: clones
            .iter()
            .map(|(path, branches)| {
                (
                    PathBuf::from(path),
                    branches.iter().copied().map(branch).collect(),
                )
            })
            .collect::<BTreeMap<_, _>>(),
        entries: entries.iter().map(ToString::to_string).collect(),
        ..Taken::default()
    }
}

/// The workspace that is kept for `asked`, with `branches` in the clone at `/git/kp/main`.
fn placed(
    hub: &mut Workspaces,
    asked: StartWorkspace,
    branches: &[&str],
    entries: &[&str],
) -> Result<Workspace, StartWorkspaceError> {
    let reading = ask(hub, asked);
    assert!(
        matches!(reading.as_slice(), [Output::ReadTaken { .. }]),
        "{reading:?}"
    );
    let outputs = hears(hub, taken(&[("/git/kp/main", branches)], entries));
    match outputs.as_slice() {
        [Output::Save { workspace, .. }] => Ok(workspace.clone()),
        [
            Output::Answer {
                answer: Answer::Started(Err(error)),
                ..
            },
        ] => Err(error.clone()),
        other => panic!("neither kept nor refused: {other:?}"),
    }
}

/// The error that `asked` is refused with at once.
fn refused(hub: &mut Workspaces, asked: StartWorkspace) -> StartWorkspaceError {
    match ask(hub, asked).as_slice() {
        [
            Output::Answer {
                answer: Answer::Started(Err(error)),
                ..
            },
        ] => error.clone(),
        other => panic!("not refused: {other:?}"),
    }
}

/// The address of a workspace and its one branch.
fn names(workspace: &Workspace) -> (String, String) {
    (
        workspace.parts().address.to_string(),
        workspace.parts().repositories[0].branches[0].to_string(),
    )
}

#[test]
fn a_workspace_is_named_kept_and_then_made() {
    let mut hub = hub_with_a_clone();
    let expected = changed(kept("kp/fix-inbox", "fix-inbox", &["fix/inbox"]), |it| {
        it.title = WorkspaceTitle::new("fix the inbox").expect("a title");
        it.prompt = Some("fix the inbox".into());
    });
    let making_it = changed(expected.clone(), |it| {
        it.unfinished = Some(Unfinished::Making)
    });

    let reading = ask(&mut hub, asking("fix the inbox"));
    let saving = hears(&mut hub, taken(&[("/git/kp/main", &["main"])], &["main"]));
    let while_saving = hub.of_project(&kp()).count();
    let making = hears(
        &mut hub,
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
    );
    let keeping = hears(
        &mut hub,
        Input::WorktreesMade {
            id: ID,
            made: Ok(()),
        },
    );
    let made = hears(
        &mut hub,
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
    );

    assert_eq!(
        reading,
        [Output::ReadTaken {
            id: ID,
            clones: vec!["/git/kp/main".into()],
            folder: "/git/kp".into(),
            compare: BTreeSet::new(),
        }]
    );
    assert_eq!(
        saving,
        [Output::Save {
            id: ID,
            workspace: making_it.clone(),
        }]
    );
    assert_eq!(while_saving, 0);
    assert_eq!(
        making,
        [
            Output::Emit(WorkspacesEvent::WorkspacePlaced {
                workspace: making_it,
                how: Placed::Started,
                asked_by: AskedBy::Me,
            }),
            Output::MakeWorktrees {
                id: ID,
                worktrees: vec![WorktreeToMake {
                    clone: "/git/kp/main".into(),
                    path: "/git/kp/fix-inbox".into(),
                    branch: branch("fix/inbox"),
                    start: BranchStart::DefaultBranch,
                    at_path: AtPath::Nothing,
                }],
                if_one_fails: IfOneFails::TakeBack {
                    within: "/git/kp".into(),
                    directory_above: None,
                },
            },
        ]
    );
    assert_eq!(
        keeping,
        [Output::Save {
            id: ID,
            workspace: expected.clone(),
        }]
    );
    assert_eq!(
        made,
        [Output::Answer {
            id: ID,
            answer: Answer::Started(Ok(expected.clone())),
        },]
    );
    assert_eq!(hub.of_project(&kp()).collect::<Vec<_>>(), [&expected]);
    assert_eq!(hub.discovered().count(), 1, "the clone alone");
}

#[test]
fn a_number_follows_a_name_when_it_its_branch_or_its_directory_is_taken() {
    let next = |workspaces, retired: &[&str], branches: &[&str], entries: &[&str]| {
        let mut hub = hub(workspaces, retired, vec![clone("/git/kp/main", PLATFORM)]);
        let workspace =
            placed(&mut hub, asking("fix inbox"), branches, entries).expect("a workspace");
        names(&workspace)
    };
    let second = ("kp/fix-inbox-2".to_owned(), "fix/inbox-2".to_owned());

    assert_eq!(
        next(
            vec![kept("kp/fix-inbox", "elsewhere", &["other"])],
            &[],
            &[],
            &[]
        ),
        second
    );
    assert_eq!(next(vec![], &["kp/fix-inbox"], &[], &[]), second);
    assert_eq!(next(vec![], &[], &["Fix/Inbox"], &[]), second);
    assert_eq!(next(vec![], &[], &["fix/inbox/ui"], &[]), second);
    assert_eq!(next(vec![], &[], &[], &["Fix-Inbox"]), second);
    assert_eq!(
        next(vec![kept("kp/old", "old", &["fix/inbox"])], &[], &[], &[]),
        second,
        "a branch that another workspace has, and the clone does not"
    );
    assert_eq!(
        next(vec![], &["kp/fix-inbox-2"], &["fix/inbox"], &[]),
        ("kp/fix-inbox-3".to_owned(), "fix/inbox-3".to_owned())
    );
}

#[test]
fn a_name_that_i_set_is_refused_when_it_is_taken_and_its_branch_gets_a_number() {
    let start = |called: &str, prompt: &str| StartWorkspace {
        name: Some(WorkspaceName::new(called).expect("a name")),
        ..asking(prompt)
    };
    let mut hub = hub(vec![], &["kp/authz"], vec![clone("/git/kp/main", PLATFORM)]);

    assert_eq!(
        placed(&mut hub, start("authz", "add login"), &[], &[]),
        Err(StartWorkspaceError::NameTaken {
            workspace: at("kp/authz")
        })
    );
    assert_eq!(
        placed(&mut hub, start("login", "add login"), &[], &["login"]),
        Err(StartWorkspaceError::PathTaken {
            path: "/git/kp/login".into()
        })
    );
    let workspace =
        placed(&mut hub, start("login", "add login"), &["feat/login"], &[]).expect("a workspace");
    assert_eq!(
        names(&workspace),
        ("kp/login".into(), "feat/login-2".into())
    );
}

#[test]
fn a_prompt_with_no_words_needs_a_name_which_is_the_branch_then() {
    let silent = StartWorkspace {
        name: Some(WorkspaceName::new("spike").expect("a name")),
        ..asking("")
    };

    let unnamed = refused(&mut hub_with_a_clone(), asking("fix the"));
    let named = placed(&mut hub_with_a_clone(), silent, &[], &[]).expect("a workspace");

    assert_eq!(unnamed, StartWorkspaceError::NoName);
    assert_eq!(names(&named), ("kp/spike".into(), "spike".into()));
    assert_eq!(named.parts().title.as_str(), "spike");
}

#[test]
fn a_branch_above_the_new_one_is_in_its_way_whatever_its_number() {
    let refused = placed(&mut hub_with_a_clone(), asking("fix inbox"), &["fix"], &[]);

    assert_eq!(
        refused,
        Err(StartWorkspaceError::BranchInTheWay {
            branch: branch("fix/inbox"),
            other: branch("fix"),
        })
    );
}

#[test]
fn a_workspace_goes_in_the_directory_of_its_folder_and_shares_the_clone_that_is_nearest() {
    let mut hub = hub(
        vec![],
        &[],
        vec![
            clone("/git/kp/main", PLATFORM),
            clone("/git/kp/My_Releases/0.19/main", PLATFORM),
        ],
    );
    let folders = |names: &[&str]| {
        names
            .iter()
            .map(|name| FolderName::new(name).expect("a folder"))
            .collect::<Vec<_>>()
    };
    let mut reads = |names: &[&str]| {
        let reading = ask(
            &mut hub,
            StartWorkspace {
                folders: folders(names),
                ..asking("fix inbox")
            },
        );
        hears(
            &mut hub,
            Input::TakenRead {
                id: ID,
                taken: Err(komrade_workspaces::ReadTakenError {
                    path: "/git/kp".into(),
                    reason: "enough".into(),
                }),
            },
        );
        match reading.as_slice() {
            [Output::ReadTaken { clones, folder, .. }] => (clones[0].clone(), folder.clone()),
            other => panic!("nothing is read: {other:?}"),
        }
    };

    assert_eq!(
        reads(&["my-releases", "0.19"]),
        (
            "/git/kp/My_Releases/0.19/main".into(),
            "/git/kp/My_Releases/0.19".into()
        )
    );
    assert_eq!(
        reads(&["my-releases", "0.20"]).1,
        Path::new("/git/kp/My_Releases/0.20")
    );
    assert_eq!(
        reads(&["next"]),
        ("/git/kp/main".into(), "/git/kp/next".into())
    );
}

#[test]
fn a_clone_with_no_checkout_is_one_to_share() {
    let mut hub = hub(vec![], &[], vec![]);
    hears(
        &mut hub,
        Input::Found {
            directory: "/git/kp".into(),
            checkouts: FoundCheckouts {
                worktrees: vec![],
                bare_clones: vec![FoundBareClone {
                    path: "/git/kp".into(),
                    origin: Some(RemoteUrl::ssh(&repository(PLATFORM))),
                }],
                ..FoundCheckouts::default()
            },
        },
    );

    let reading = ask(&mut hub, asking("fix inbox"));

    assert_eq!(
        reading,
        [Output::ReadTaken {
            id: ID,
            clones: vec!["/git/kp".into()],
            folder: "/git/kp".into(),
            compare: BTreeSet::new(),
        }]
    );
}

#[test]
fn a_workspace_of_several_repositories_has_one_branch_and_ends_with_the_directory_above() {
    let mut hub = hub(
        vec![],
        &[],
        vec![
            clone("/git/kp/docs", DOCS),
            clone("/git/kp/platform", PLATFORM),
        ],
    );

    ask(&mut hub, asking("fix links"));
    let saving = hears(
        &mut hub,
        taken(
            &[("/git/kp/docs", &["fix/links"]), ("/git/kp/platform", &[])],
            &[],
        ),
    );
    let making = hears(
        &mut hub,
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
    );
    hears(
        &mut hub,
        Input::WorktreesMade {
            id: ID,
            made: Ok(()),
        },
    );
    hears(
        &mut hub,
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
    );
    let discovered = hub.discovered().count();
    hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request: Request::End {
                workspace: at("kp/fix-links-2"),
                how: End::Remove,
                consent: Consent {
                    lose_work: BTreeSet::from([
                        "/git/kp/fix-links-2/docs".into(),
                        "/git/kp/fix-links-2/platform".into(),
                    ]),
                    ..Consent::default()
                },
                caller: None,
            },
        },
    );
    let worktrees = ["/git/kp/fix-links-2/docs", "/git/kp/fix-links-2/platform"];
    let work = worktrees.map(|path| {
        Ok(WorkAt {
            path: path.into(),
            is_there: true,
            repository: None,
            branch: Some(branch("fix/links-2")),
            head: None,
            work: WorkToLose {
                uncommitted: 1,
                unpushed: 0,
                only_tagged: 0,
            },
            nested: Vec::new(),
            worktrees: BTreeSet::new(),
        })
    });
    let work = work.into();
    hears(&mut hub, Input::WorkRead { id: ID, work });
    hears(
        &mut hub,
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
    );
    let vacated = Ok(());
    let removing = hears(&mut hub, Input::Vacated { id: ID, vacated });
    let left = Some(LeftBehind {
        path: "/git/kp/fix-links-2".into(),
        reason: "it holds `notes`".into(),
    });
    hears(
        &mut hub,
        Input::WorktreesRemoved {
            id: ID,
            failed: Vec::new(),
            left: left.clone(),
        },
    );
    let forgotten = Ok(());
    let ended = hears(&mut hub, Input::Forgotten { id: ID, forgotten });

    assert!(
        matches!(ended.last(), Some(Output::Answer { answer: Answer::EndedNoting { left: said, .. }, .. }) if *said == left),
        "{ended:?}"
    );
    assert!(matches!(saving.as_slice(), [Output::Save { .. }]));
    let worktree = |clone: &str, path: &str| WorktreeToMake {
        clone: clone.into(),
        path: path.into(),
        branch: branch("fix/links-2"),
        start: BranchStart::DefaultBranch,
        at_path: AtPath::Nothing,
    };
    assert_eq!(
        making[1],
        Output::MakeWorktrees {
            id: ID,
            worktrees: vec![
                worktree("/git/kp/docs", "/git/kp/fix-links-2/docs"),
                worktree("/git/kp/platform", "/git/kp/fix-links-2/platform"),
            ],
            if_one_fails: IfOneFails::TakeBack {
                within: "/git/kp".into(),
                directory_above: Some("/git/kp/fix-links-2".into()),
            },
        }
    );
    assert_eq!(discovered, 2, "the clones alone");
    assert_eq!(
        removing,
        [Output::RemoveWorktrees {
            id: ID,
            worktrees: worktrees
                .map(|path| WorktreeToRemove {
                    path: path.into(),
                    if_work_is_lost: IfWorkIsLost::LoseIt,
                    named: BTreeSet::new(),
                    merged_at: None,
                })
                .into(),
            within: "/git/kp".into(),
            directory_above: Some("/git/kp/fix-links-2".into()),
        }]
    );
}

#[test]
fn the_directory_of_a_workspace_holds_its_worktrees_when_its_project_has_several_repositories() {
    let made_in = |found: Vec<FoundWorktree>, named: &[&str], default_set: &[&str]| {
        let mut hub = hub(vec![], &[], found);
        let default_repositories = kp_with(default_set).repositories;
        let project = HubProject {
            default_repositories,
            ..kp_with(named)
        };
        let projects = vec![project];
        hears(
            &mut hub,
            Input::ProjectsStated {
                projects,
                elsewhere: BTreeMap::new(),
            },
        );
        let kept = placed(
            &mut hub,
            StartWorkspace {
                repositories: vec![repository(PLATFORM)],
                ..asking("fix links")
            },
            &["main"],
            &["main"],
        )
        .expect("a workspace");
        let worktrees = kept.worktrees(Path::new("/git/kp"));
        (kept.parts().layout, worktrees)
    };
    let platform = || clone("/git/kp/main", PLATFORM);
    let itself = (Layout::IsWorktree, vec![PathBuf::from("/git/kp/fix-links")]);
    let above = (
        Layout::HoldsWorktrees,
        vec![PathBuf::from("/git/kp/fix-links/platform")],
    );

    assert_eq!(made_in(vec![platform()], &[], &[]), itself);
    assert_eq!(made_in(vec![platform()], &[PLATFORM], &[]), itself);
    assert_eq!(made_in(vec![platform()], &[DOCS], &[]), above, "named");
    assert_eq!(
        made_in(vec![platform()], &[], &[DOCS]),
        above,
        "in the default set"
    );
    let docs = clone("/git/kp/docs", DOCS);
    assert_eq!(made_in(vec![platform(), docs], &[], &[]), above, "found");
}

#[test]
fn a_child_starts_from_the_top_branch_of_its_parent_and_a_base_finds_the_parent_that_has_it() {
    let authz = || {
        hub(
            vec![kept("kp/authz", "authz", &["feat/authz", "feat/authz-ui"])],
            &[],
            vec![clone("/git/kp/main", PLATFORM)],
        )
    };
    let there: &[&str] = &["main", "feat/authz", "feat/authz-ui"];
    let of_parent = StartWorkspace {
        parent: Some(at("kp/authz")),
        ..asking("add roles")
    };
    let of_base = |base: &str| StartWorkspace {
        base: Some(branch(base)),
        ..asking("add roles")
    };

    let child = placed(&mut authz(), of_parent.clone(), there, &[]).expect("a workspace");
    let based = placed(&mut authz(), of_base("feat/authz"), there, &[]).expect("a workspace");
    let gone = placed(&mut authz(), of_parent, &["main"], &[]);
    let nowhere = placed(&mut authz(), of_base("feat/gone"), there, &[]);

    assert_eq!(child.parts().parent, Some(at("kp/authz")));
    assert_eq!(
        child.parts().repositories[0].base,
        Some(branch("feat/authz-ui"))
    );
    assert_eq!(based.parts().parent, Some(at("kp/authz")));
    assert_eq!(
        based.parts().repositories[0].base,
        Some(branch("feat/authz"))
    );
    assert_eq!(
        gone,
        Err(StartWorkspaceError::NoBase {
            branch: branch("feat/authz-ui")
        })
    );
    assert_eq!(
        nowhere,
        Err(StartWorkspaceError::NoBase {
            branch: branch("feat/gone")
        })
    );
}

#[test]
fn an_archived_workspace_is_no_parent_of_what_starts_from_its_branch() {
    let archived = changed(kept("kp/authz", "authz", &["feat/authz"]), |it| {
        it.archived_at = DateTime::from_timestamp(1_900_000_000, 0);
    });
    let parent_of = |workspaces: Vec<Workspace>| {
        let mut hub = hub(workspaces, &[], vec![clone("/git/kp/main", PLATFORM)]);
        let from_its_branch = StartWorkspace {
            base: Some(branch("feat/authz")),
            ..asking("add roles")
        };
        let started = placed(&mut hub, from_its_branch, &["main", "feat/authz"], &[]);
        started.expect("a workspace").parts().parent.clone()
    };
    let again = kept("kp/authz-again", "authz-again", &["feat/authz"]);

    assert_eq!(parent_of(vec![archived.clone()]), None);
    let of_the_one_there = parent_of(vec![archived, again]);
    assert_eq!(of_the_one_there, Some(at("kp/authz-again")));
}

#[test]
fn the_branch_of_an_archived_workspace_is_free_once_git_has_it_no_more() {
    let archived = changed(kept("kp/authz", "authz", &["feat/authz"]), |it| {
        it.archived_at = DateTime::from_timestamp(1_900_000_000, 0);
    });
    let half_archived = changed(archived.clone(), |it| {
        it.unfinished = Some(Unfinished::Ending {
            if_work_is_lost: IfWorkIsLost::Refuse,
        });
    });
    let on_its_branch = |workspace: &Workspace, there: &[&str]| {
        let mut hub = hub(
            vec![workspace.clone()],
            &[],
            vec![clone("/git/kp/main", PLATFORM)],
        );
        let asked = StartWorkspace {
            branch: Some(StartOn::New {
                branch: branch("feat/authz"),
            }),
            ..asking("roles")
        };
        placed(&mut hub, asked, there, &[])
    };
    let taken = StartWorkspaceError::BranchTaken {
        branch: branch("feat/authz"),
    };

    let started = on_its_branch(&archived, &["main"]).expect("a workspace");
    assert_eq!(
        started.parts().repositories[0].branches,
        [branch("feat/authz")]
    );
    let there = ["main", "feat/authz"];
    assert_eq!(on_its_branch(&archived, &there), Err(taken.clone()));
    assert_eq!(
        on_its_branch(&half_archived, &["main"]),
        Err(taken),
        "it may still have it"
    );
}

#[test]
fn a_base_that_one_repository_has_leaves_the_others_on_their_default_branch() {
    let mut hub = hub(
        vec![],
        &[],
        vec![
            clone("/git/kp/docs", DOCS),
            clone("/git/kp/platform", PLATFORM),
        ],
    );

    ask(
        &mut hub,
        StartWorkspace {
            base: Some(branch("next")),
            ..asking("fix links")
        },
    );
    let saving = hears(
        &mut hub,
        taken(
            &[("/git/kp/docs", &["main"]), ("/git/kp/platform", &["next"])],
            &[],
        ),
    );

    let [Output::Save { workspace, .. }] = saving.as_slice() else {
        panic!("not kept: {saving:?}");
    };
    let bases: Vec<_> = workspace
        .parts()
        .repositories
        .iter()
        .map(|touched| touched.base.clone())
        .collect();
    assert_eq!(bases, [None, Some(branch("next"))]);
}

#[test]
fn removing_a_parent_leaves_its_children_with_none() {
    let child = changed(kept("kp/roles", "roles", &["feat/roles"]), |it| {
        it.parent = Some(at("kp/authz"))
    });
    let parents = |hub: &Workspaces| {
        hub.of_project(&kp())
            .map(|workspace| workspace.parts().parent.clone())
            .collect::<Vec<_>>()
    };
    let mut removing = hub(
        vec![kept("kp/authz", "authz", &["feat/authz"]), child.clone()],
        &[],
        vec![],
    );

    let before = parents(&removing);
    hears(
        &mut removing,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request: Request::End {
                workspace: at("kp/authz"),
                how: End::Remove,
                consent: Consent::default(),
                caller: None,
            },
        },
    );
    for input in [
        Input::WorkRead {
            id: ID,
            work: vec![],
        },
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
        Input::Vacated {
            id: ID,
            vacated: Ok(()),
        },
        Input::WorktreesRemoved {
            id: ID,
            left: None,
            failed: vec![],
        },
        Input::Forgotten {
            id: ID,
            forgotten: Ok(()),
        },
    ] {
        hears(&mut removing, input);
    }
    let after_a_restart = hub(vec![child], &["kp/authz"], vec![]);

    assert_eq!(before, [None, Some(at("kp/authz"))]);
    assert_eq!(parents(&removing), [None]);
    assert_eq!(parents(&after_a_restart), [None]);
}

/// `kp/fix-inbox` in a hub that was told that its worktree was not made, and what follows from that.
fn not_made(error: MakeWorktreeError, left: Vec<TakeBackError>) -> (Workspaces, Vec<Output>) {
    not_made_in(error, left, None)
}

/// The same, where `directory` stays.
fn not_made_in(
    error: MakeWorktreeError,
    left: Vec<TakeBackError>,
    directory: Option<Box<LeftBehind>>,
) -> (Workspaces, Vec<Output>) {
    let mut hub = hub_with_a_clone();
    placed(&mut hub, asking("fix inbox"), &[], &[]).expect("a workspace");
    let saved = Ok(());
    hears(&mut hub, Input::Saved { id: ID, saved });
    let made = Err(WorktreesNotMade {
        error,
        left,
        directory,
    });
    let failed = hears(&mut hub, Input::WorktreesMade { id: ID, made });
    (hub, failed)
}

fn disk_is_full() -> MakeWorktreeError {
    MakeWorktreeError::NotMade {
        path: "/git/kp/fix-inbox".into(),
        reason: "the disk is full".into(),
    }
}

#[test]
fn a_workspace_whose_worktree_was_not_made_is_withdrawn_and_can_be_asked_for_again() {
    let (mut hub, withdrawing) = not_made(disk_is_full(), vec![]);
    let forgotten = Ok(());
    let answered = hears(&mut hub, Input::Forgotten { id: ID, forgotten });
    let of_project = hub.of_project(&kp()).count();
    let again = placed(&mut hub, asking("fix inbox"), &[], &[]);

    assert_eq!(
        withdrawing,
        [Output::Withdraw {
            id: ID,
            workspace: at("kp/fix-inbox"),
        }]
    );
    let [
        Output::Emit(WorkspacesEvent::WorkspaceWithdrawn { workspace }),
        Output::Answer { answer, .. },
    ] = answered.as_slice()
    else {
        panic!("not withdrawn: {answered:?}");
    };
    assert_eq!(workspace.parts().address, at("kp/fix-inbox"));
    let error = disk_is_full();
    let taken_back = StartWorkspaceError::TakenBack {
        error,
        directory: None,
    };
    assert_eq!(*answer, Answer::Started(Err(taken_back)));
    assert_eq!(of_project, 0);
    assert_eq!(
        again.expect("the name is free").parts().address,
        at("kp/fix-inbox")
    );
}

#[test]
fn a_directory_that_stays_of_a_workspace_that_was_taken_back_is_named() {
    let mut hub = hub_with_a_clone();
    placed(&mut hub, asking("fix inbox"), &[], &[]).expect("a workspace");
    let saved = Ok(());
    hears(&mut hub, Input::Saved { id: ID, saved });
    let made = Err(WorktreesNotMade {
        error: disk_is_full(),
        left: vec![],
        directory: Some(Box::new(LeftBehind {
            path: "/git/kp/fix-inbox".into(),
            reason: "it holds `notes`".into(),
        })),
    });
    hears(&mut hub, Input::WorktreesMade { id: ID, made });
    let forgotten = Ok(());

    let answered = hears(&mut hub, Input::Forgotten { id: ID, forgotten });

    let [
        Output::Emit(WorkspacesEvent::WorkspaceWithdrawn { .. }),
        Output::Answer {
            answer: Answer::Started(Err(error)),
            ..
        },
    ] = answered.as_slice()
    else {
        panic!("not withdrawn: {answered:?}");
    };
    let named = ". The directory `/git/kp/fix-inbox` was not removed, because it holds `notes`";
    assert!(error.to_string().ends_with(named), "{error}");
}

#[test]
fn a_workspace_of_which_something_stays_is_kept_and_says_what() {
    let left = TakeBackError::Branch {
        branch: branch("fix/inbox"),
        reason: "it moved on".into(),
    };
    let half_made = MakeWorktreeError::HalfMade {
        path: "/git/kp/fix-inbox".into(),
        reason: "a hook failed".into(),
        error: Box::new(left.clone()),
    };

    for (error, left) in [(disk_is_full(), vec![left]), (half_made, vec![])] {
        let (hub, failed) = not_made(error.clone(), left.clone());

        let error = StartWorkspaceError::NotMade {
            workspace: at("kp/fix-inbox"),
            error: Box::new(WorktreesNotMade {
                error,
                left,
                directory: None,
            }),
        };
        assert!(error.to_string().contains("it moved on"), "{error}");
        assert_eq!(
            failed,
            [Output::Answer {
                id: ID,
                answer: Answer::Started(Err(error)),
            }]
        );
        assert_eq!(hub.of_project(&kp()).count(), 1);
    }
}

#[test]
fn a_directory_that_stays_is_named_unless_what_is_left_says_where_it_is() {
    let branch = TakeBackError::Branch {
        branch: branch("fix/inbox"),
        reason: "it moved on".into(),
    };
    let platform = || PathBuf::from("/git/kp/fix-inbox/platform");
    let gone = TakeBackError::Worktree {
        error: RemoveWorktreeError::NothingFound {
            path: platform(),
            reason: "its disk may be missing".into(),
        },
    };
    let there = TakeBackError::Worktree {
        error: RemoveWorktreeError::NotRemoved {
            path: platform(),
            reason: "a file is in use".into(),
        },
    };
    let half_made = |error: &TakeBackError| MakeWorktreeError::HalfMade {
        path: platform(),
        reason: "a hook failed".into(),
        error: Box::new(error.clone()),
    };
    let named = ". The directory `/git/kp/fix-inbox` was not removed, because it holds `notes`";

    for (error, left, is_named) in [
        (disk_is_full(), vec![branch.clone()], true),
        (disk_is_full(), vec![gone.clone()], true),
        (disk_is_full(), vec![there.clone()], false),
        (disk_is_full(), vec![branch.clone(), there.clone()], false),
        (half_made(&branch), vec![], true),
        (half_made(&there), vec![], false),
        (half_made(&branch), vec![there], false),
    ] {
        let directory = LeftBehind {
            path: "/git/kp/fix-inbox".into(),
            reason: "it holds `notes`".into(),
        };
        let (_, failed) = not_made_in(error, left, Some(Box::new(directory)));

        let [
            Output::Answer {
                answer: Answer::Started(Err(error)),
                ..
            },
        ] = failed.as_slice()
        else {
            panic!("it is kept: {failed:?}");
        };
        assert_eq!(error.to_string().ends_with(named), is_named, "{error}");
    }
}

#[test]
fn a_workspace_whose_record_was_not_withdrawn_is_still_kept() {
    let (mut hub, _) = not_made(disk_is_full(), vec![]);
    let reason = "the disk is full".into();
    let forgotten = Err(WorkspaceStoreError { reason });

    let answered = hears(&mut hub, Input::Forgotten { id: ID, forgotten });

    assert_eq!(
        answered,
        [Output::Answer {
            id: ID,
            answer: Answer::Started(Err(StartWorkspaceError::NotMade {
                workspace: at("kp/fix-inbox"),
                error: Box::new(WorktreesNotMade {
                    error: disk_is_full(),
                    left: vec![],
                    directory: None,
                }),
            })),
        }]
    );
    assert_eq!(hub.of_project(&kp()).count(), 1);
}

#[test]
fn a_directory_that_stays_is_named_also_when_the_record_was_not_withdrawn() {
    let mut hub = hub_with_a_clone();
    placed(&mut hub, asking("fix inbox"), &[], &[]).expect("a workspace");
    let saved = Ok(());
    hears(&mut hub, Input::Saved { id: ID, saved });
    let made = Err(WorktreesNotMade {
        error: disk_is_full(),
        left: vec![],
        directory: Some(Box::new(LeftBehind {
            path: "/git/kp/fix-inbox".into(),
            reason: "it holds `notes`".into(),
        })),
    });
    hears(&mut hub, Input::WorktreesMade { id: ID, made });
    let reason = "the disk is full".into();
    let forgotten = Err(WorkspaceStoreError { reason });

    let answered = hears(&mut hub, Input::Forgotten { id: ID, forgotten });

    let [
        Output::Answer {
            answer: Answer::Started(Err(error)),
            ..
        },
    ] = answered.as_slice()
    else {
        panic!("it is kept: {answered:?}");
    };
    let named = ". The directory `/git/kp/fix-inbox` was not removed, because it holds `notes`";
    assert!(error.to_string().ends_with(named), "{error}");
}

#[test]
fn a_project_of_another_hub_is_refused_with_the_name_of_that() {
    let mut machine = hub_with_a_clone();
    let studio = MachineName::new("studio").expect("a machine name");
    let other = ProjectName::new("other").expect("a project name");
    let hubs = BTreeMap::from([(other.clone(), studio.clone())]);
    let stated_with = |elsewhere| Input::ProjectsStated {
        projects: vec![kp_with(&[PLATFORM])],
        elsewhere,
    };
    let in_the_other = || StartWorkspace {
        project: other.clone(),
        ..asking("fix inbox")
    };

    hears(&mut machine, stated_with(hubs));
    let error = refused(&mut machine, in_the_other());

    assert_eq!(
        error.to_string(),
        "the hub of the project `other` is `studio`, and komrade does not reach that yet"
    );
    hears(&mut machine, stated_with(BTreeMap::new()));
    let gone = refused(&mut machine, in_the_other());
    assert_eq!(gone, StartWorkspaceError::NoProject { project: other });
}

#[test]
fn what_cannot_be_started_is_refused_before_anything_is_read() {
    let mut machine = hub_with_a_clone();
    let devbox = MachineName::new("devbox").expect("a machine name");
    let other = ProjectName::new("other").expect("a project name");

    assert_eq!(
        refused(
            &mut machine,
            StartWorkspace {
                project: other.clone(),
                ..asking("fix inbox")
            }
        ),
        StartWorkspaceError::NoProject { project: other }
    );
    assert_eq!(
        refused(
            &mut machine,
            StartWorkspace {
                placement: Placement::Machine {
                    machine: devbox.clone()
                },
                ..asking("fix inbox")
            }
        ),
        StartWorkspaceError::NoMachine { machine: devbox }
    );
    assert_eq!(
        refused(
            &mut machine,
            StartWorkspace {
                repositories: vec![repository(DOCS)],
                ..asking("fix inbox")
            }
        ),
        StartWorkspaceError::NotOfProject {
            repository: repository(DOCS),
            project: kp(),
        }
    );
    assert_eq!(
        refused(
            &mut machine,
            StartWorkspace {
                parent: Some(at("kp/gone")),
                ..asking("fix inbox")
            }
        ),
        StartWorkspaceError::NoParent {
            parent: at("kp/gone"),
            project: kp(),
        }
    );
    assert_eq!(
        refused(&mut hub(vec![], &[], vec![]), asking("fix inbox")),
        StartWorkspaceError::NoRepository { project: kp() }
    );
    assert_eq!(
        refused(
            &mut hub(vec![], &[], vec![clone("/git/kp", PLATFORM)]),
            asking("fix inbox")
        ),
        StartWorkspaceError::InCheckout {
            path: "/git/kp".into()
        }
    );
    let fork = "github.com/tom/platform";
    assert_eq!(
        refused(
            &mut hub(
                vec![],
                &[],
                vec![clone("/git/kp/main", PLATFORM), clone("/git/kp/fork", fork)]
            ),
            asking("fix inbox")
        ),
        StartWorkspaceError::SameDirectory {
            name: "platform".into()
        }
    );
}

/// `kp`, at `/git/kp`, on the repositories `named`.
fn kp_on(named: &[&str]) -> Input {
    Input::ProjectsStated {
        elsewhere: BTreeMap::new(),
        projects: vec![kp_with(named)],
    }
}

fn kp_with(named: &[&str]) -> HubProject {
    HubProject {
        codes: BTreeMap::new(),
        name: kp(),
        aliases: BTreeSet::new(),
        directory: Some("/git/kp".into()),
        repositories: named
            .iter()
            .map(|text| text.parse::<NamedRepository>().expect("a repository"))
            .collect(),
        default_repositories: BTreeSet::new(),
    }
}

fn url(text: &str) -> RemoteUrl {
    text.parse().expect("the URL of a remote")
}

#[test]
fn a_repository_with_no_clone_is_cloned_while_other_requests_go_on() {
    let mut hub = hub_with_a_clone();
    hears(&mut hub, kp_on(&["https://github.com/acme/docs.git"]));
    let (first, second, other) = (ID, RequestId::new(2), RequestId::new(3));
    let docs = PathBuf::from("/git/kp/docs");

    let cloning = hears(&mut hub, start_on(first, &[DOCS, PLATFORM]));
    let waits = hears(&mut hub, start_on(second, &[DOCS]));
    let goes_on = hears(&mut hub, start_on(other, &[PLATFORM]));
    let while_naming = hears(
        &mut hub,
        Input::Cloned {
            path: docs.clone(),
            cloned: Ok(Some(branch("trunk"))),
        },
    );
    let mut not_read = |id| {
        let outputs = hears(
            &mut hub,
            Input::TakenRead {
                id,
                taken: Err(komrade_workspaces::ReadTakenError {
                    path: "/git/kp".into(),
                    reason: "enough".into(),
                }),
            },
        );
        outputs[1..].to_vec()
    };
    let then = not_read(other);
    let at_last = not_read(first);

    assert_eq!(
        cloning,
        [Output::Clone {
            url: url("https://github.com/acme/docs.git"),
            path: docs.clone(),
        }]
    );
    assert_eq!(waits, [], "it is cloned once");
    assert!(
        matches!(goes_on.as_slice(), [Output::ReadTaken { id, .. }] if *id == other),
        "{goes_on:?}"
    );
    assert_eq!(while_naming, []);
    assert_eq!(
        then,
        [Output::ReadTaken {
            id: first,
            clones: vec![docs.clone(), "/git/kp/main".into()],
            folder: "/git/kp".into(),
            compare: BTreeSet::new(),
        }]
    );
    assert_eq!(
        at_last,
        [Output::ReadTaken {
            id: second,
            clones: vec![docs.clone()],
            folder: "/git/kp".into(),
            compare: BTreeSet::new(),
        }],
        "each that waited goes on"
    );
    let discovered = hub.discovered().find(|found| found.worktree.path == docs);
    assert_eq!(
        discovered.map(|found| found.worktree),
        Some(FoundWorktree {
            path: docs,
            origin: Some(url("https://github.com/acme/docs.git")),
            branch: Some(branch("trunk")),
            kind: WorktreeKind::Clone,
        })
    );
}

#[test]
fn a_clone_comes_from_the_real_url_or_the_form_of_the_other_clones_or_over_ssh() {
    let from = |named: &str, origins: &[&str]| {
        let found = origins.iter().enumerate().map(|(index, origin)| {
            let path = format!("/git/other/{index}");
            FoundWorktree {
                origin: Some(url(origin)),
                ..clone(&path, PLATFORM)
            }
        });
        let other = HubProject {
            codes: BTreeMap::new(),
            name: "other".parse().expect("a project name"),
            aliases: BTreeSet::new(),
            directory: Some("/git/other".into()),
            repositories: BTreeSet::new(),
            default_repositories: BTreeSet::new(),
        };
        let mut hub = hub(vec![], &[], vec![]);
        let projects = vec![kp_with(&[named]), other];
        hears(
            &mut hub,
            Input::ProjectsStated {
                projects,
                elsewhere: BTreeMap::new(),
            },
        );
        hears(
            &mut hub,
            Input::Found {
                directory: "/git/other".into(),
                checkouts: FoundCheckouts {
                    worktrees: found.collect(),
                    ..FoundCheckouts::default()
                },
            },
        );
        match ask(&mut hub, asking("fix links")).as_slice() {
            [Output::Clone { url, .. }] => url.to_string(),
            other => panic!("not cloned: {other:?}"),
        }
    };
    let over_https = "https://github.com/acme/platform";
    let over_ssh = "git@github.com:acme/platform.git";
    let port = "ssh://git@github.com:2222/acme/docs.git";

    assert_eq!(from(port, &["https://github.com/acme/docs"]), port);
    assert_eq!(from(DOCS, &[over_https, port]), port, "one that was seen");
    assert_eq!(
        from(
            DOCS,
            &[over_ssh, over_https, "https://github.com/tom/notes"]
        ),
        "https://github.com/acme/docs",
        "the form that most have"
    );
    assert_eq!(
        from(DOCS, &["https://gitlab.com/acme/platform"]),
        "git@github.com:acme/docs.git"
    );
}

/// The request `id` for a workspace on `repositories`.
fn start_on(id: RequestId, repositories: &[&str]) -> Input {
    Input::Asked {
        id,
        asked_by: AskedBy::Me,
        request: Request::Start(StartWorkspace {
            repositories: repositories.iter().copied().map(repository).collect(),
            ..asking("fix links")
        }),
    }
}

fn key_refused() -> MakeCloneError {
    MakeCloneError::KeyRefused {
        url: "git@github.com:acme/docs.git".into(),
        reason: "Permission denied (publickey).".into(),
    }
}

/// The clone of the docs in `kp`, which was made or was not.
fn docs_cloned(cloned: Result<Option<BranchName>, MakeCloneError>) -> Input {
    Input::Cloned {
        path: "/git/kp/docs".into(),
        cloned,
    }
}

/// The answer that refuses the request `id` with `error`.
fn refusal(id: RequestId, error: StartWorkspaceError) -> Output {
    Output::Answer {
        id,
        answer: Answer::Started(Err(error)),
    }
}

/// The hub of `kp`, named with the docs, which are being cloned for the request [`ID`].
fn hub_that_clones_the_docs() -> Workspaces {
    let mut hub = hub_with_a_clone();
    hears(&mut hub, kp_on(&[DOCS]));
    let cloning = hears(&mut hub, start_on(ID, &[DOCS]));
    assert!(
        matches!(cloning.as_slice(), [Output::Clone { .. }]),
        "{cloning:?}"
    );
    hub
}

#[test]
fn a_clone_that_is_not_made_refuses_the_workspaces_that_wait_for_it() {
    let mut hub = hub_with_a_clone();
    hears(&mut hub, kp_on(&[DOCS]));
    let second = RequestId::new(2);

    let cloning = hears(&mut hub, start_on(ID, &[DOCS]));
    let waits = hears(&mut hub, start_on(second, &[DOCS, PLATFORM]));
    let refused = hears(&mut hub, docs_cloned(Err(key_refused())));

    assert_eq!(
        cloning,
        [Output::Clone {
            url: url("git@github.com:acme/docs.git"),
            path: "/git/kp/docs".into(),
        }]
    );
    assert_eq!(waits, [], "it is cloned once");
    let not_cloned = StartWorkspaceError::NotCloned {
        machine: laptop(),
        error: key_refused(),
    };
    let said = not_cloned.to_string();
    assert!(said.contains("`laptop`"), "{said}");
    assert_eq!(
        refused,
        [refusal(ID, not_cloned.clone()), refusal(second, not_cloned)]
    );
    assert_eq!(hub.of_project(&kp()).count(), 0);
}

#[test]
fn a_workspace_that_waits_for_a_clone_is_being_made_until_the_clone_failed() {
    let mut hub = hub_that_clones_the_docs();
    let while_cloning = hub.left_in(&kp());
    hears(&mut hub, docs_cloned(Err(key_refused())));

    assert_eq!(while_cloning, Err(LeftInError::BeingMade { project: kp() }));
    assert_eq!(hub.left_in(&kp()), Ok(BTreeSet::new()));
}

#[test]
fn a_second_report_of_a_clone_does_nothing() {
    for cloned in [Ok(Some(branch("main"))), Err(key_refused())] {
        let mut hub = hub_that_clones_the_docs();
        hears(&mut hub, docs_cloned(cloned.clone()));
        let before = hub.clone();

        assert_eq!(hears(&mut hub, docs_cloned(cloned)), []);
        assert_eq!(hub, before);
    }
}

#[test]
fn asking_again_after_a_clone_failed_clones_again() {
    let mut hub = hub_that_clones_the_docs();
    hears(&mut hub, docs_cloned(Err(key_refused())));

    let again = hears(&mut hub, start_on(ID, &[DOCS]));

    assert!(
        matches!(again.as_slice(), [Output::Clone { .. }]),
        "{again:?}"
    );
}

#[test]
fn a_workspace_that_waited_for_a_clone_is_looked_at_anew() {
    let main = || docs_cloned(Ok(Some(branch("main"))));

    let mut gone = hub_that_clones_the_docs();
    hears(
        &mut gone,
        Input::ProjectsStated {
            projects: vec![],
            elsewhere: BTreeMap::new(),
        },
    );
    assert_eq!(
        hears(&mut gone, main()),
        [refusal(
            ID,
            StartWorkspaceError::NoProject { project: kp() }
        )]
    );

    let mut moved = hub_that_clones_the_docs();
    hears(
        &mut moved,
        Input::ProjectsStated {
            elsewhere: BTreeMap::new(),
            projects: vec![HubProject {
                codes: BTreeMap::new(),
                name: kp(),
                aliases: BTreeSet::new(),
                directory: Some("/work".into()),
                repositories: BTreeSet::new(),
                default_repositories: BTreeSet::new(),
            }],
        },
    );
    let checkouts = FoundCheckouts::default();
    hears(
        &mut moved,
        Input::Found {
            directory: "/work".into(),
            checkouts,
        },
    );
    assert_eq!(
        hears(&mut moved, main()),
        [refusal(
            ID,
            StartWorkspaceError::NotOfProject {
                repository: repository(DOCS),
                project: kp(),
            }
        )],
        "neither named nor below the new directory"
    );
}

#[test]
fn a_name_that_was_taken_while_a_clone_was_made_is_refused() {
    let mut hub = hub_with_a_clone();
    hears(&mut hub, kp_on(&[DOCS]));
    let (adopting, links) = (RequestId::new(2), at("kp/links"));
    ask(
        &mut hub,
        StartWorkspace {
            name: Some(links.name.clone()),
            ..asking("fix links")
        },
    );
    hears(
        &mut hub,
        Input::Asked {
            id: adopting,
            asked_by: AskedBy::Me,
            request: Request::Adopt {
                path: "/git/kp/main".into(),
                name: Some(links.name.clone()),
            },
        },
    );
    hears(
        &mut hub,
        Input::Saved {
            id: adopting,
            saved: Ok(()),
        },
    );
    hears(
        &mut hub,
        Input::Enrolled {
            id: adopting,
            enrolled: Ok(()),
        },
    );

    hears(&mut hub, docs_cloned(Ok(Some(branch("main")))));
    let refused = hears(
        &mut hub,
        taken(&[("/git/kp/docs", &[]), ("/git/kp/main", &[])], &[]),
    );

    assert_eq!(
        refused,
        [refusal(
            ID,
            StartWorkspaceError::NameTaken { workspace: links }
        )]
    );
}

#[test]
fn a_workspace_with_two_clones_is_refused_once_and_the_late_one_is_discovered() {
    let web = "github.com/acme/web";
    let mut hub = hub_with_a_clone();
    hears(&mut hub, kp_on(&[DOCS, web]));

    let cloning = hears(&mut hub, start_on(ID, &[DOCS, web]));
    let refused = hears(&mut hub, docs_cloned(Err(key_refused())));
    let late = hears(
        &mut hub,
        Input::Cloned {
            path: "/git/kp/web".into(),
            cloned: Ok(Some(branch("main"))),
        },
    );
    let goes_on = hears(&mut hub, start_on(ID, &[web]));

    assert_eq!(cloning.len(), 2, "{cloning:?}");
    assert_eq!(
        refused,
        [refusal(
            ID,
            StartWorkspaceError::NotCloned {
                machine: laptop(),
                error: key_refused(),
            }
        )]
    );
    assert_eq!(late, []);
    let discovered: Vec<_> = hub.discovered().map(|found| found.worktree.path).collect();
    assert_eq!(
        discovered,
        [Path::new("/git/kp/main"), Path::new("/git/kp/web")]
    );
    assert!(
        matches!(goes_on.as_slice(), [Output::ReadTaken { clones, .. }] if *clones == [Path::new("/git/kp/web")]),
        "{goes_on:?}"
    );
}

#[test]
fn a_clone_goes_where_it_is_found_and_never_where_another_one_goes() {
    let mut hub = hub(vec![], &[], vec![]);
    hears(
        &mut hub,
        kp_on(&["github.com/acme/.github", "github.com/tom/github"]),
    );
    let on = |of: &str| StartWorkspace {
        repositories: vec![repository(of)],
        ..asking("fix links")
    };

    let hidden = ask(&mut hub, on("github.com/acme/.github"));
    let same_path = refused(&mut hub, on("github.com/tom/github"));

    assert_eq!(
        hidden,
        [Output::Clone {
            url: url("git@github.com:acme/.github.git"),
            path: "/git/kp/github".into(),
        }]
    );
    assert_eq!(
        same_path,
        StartWorkspaceError::NotCloned {
            machine: laptop(),
            error: MakeCloneError::PathTaken {
                path: "/git/kp/github".into()
            },
        }
    );
}

#[test]
fn a_workspace_never_goes_where_a_clone_is_being_made() {
    let called_docs = |folders: Vec<FolderName>| StartWorkspace {
        folders,
        name: Some(WorkspaceName::new("docs").expect("a name")),
        repositories: vec![repository(PLATFORM)],
        ..asking("write docs")
    };
    let docs = PathBuf::from("/git/kp/docs");
    let in_docs = vec![FolderName::new("docs").expect("a folder")];

    let mut hub = hub_that_clones_the_docs();
    ask(&mut hub, called_docs(vec![]));
    let set = hears(&mut hub, taken(&[("/git/kp/main", &[])], &["main"]));
    let below = refused(&mut hub_that_clones_the_docs(), called_docs(in_docs));

    assert_eq!(
        set,
        [refusal(
            ID,
            StartWorkspaceError::PathTaken { path: docs.clone() }
        )]
    );
    assert_eq!(below, StartWorkspaceError::InCheckout { path: docs });
}

#[test]
fn a_workspace_never_goes_where_a_clone_came_after_the_names_were_read() {
    let mut hub = hub_that_clones_the_docs();
    let called_docs = StartWorkspace {
        name: Some(WorkspaceName::new("docs").expect("a name")),
        repositories: vec![repository(PLATFORM)],
        ..asking("write docs")
    };

    ask(&mut hub, called_docs);
    hears(&mut hub, docs_cloned(Ok(Some(branch("main")))));
    let answers = hears(&mut hub, taken(&[("/git/kp/main", &[])], &["main"]));

    assert_eq!(
        answers.first(),
        Some(&refusal(
            ID,
            StartWorkspaceError::PathTaken {
                path: "/git/kp/docs".into()
            }
        ))
    );
}

#[test]
fn what_no_clone_can_change_is_refused_before_one_is_made() {
    let called = |name: &str| StartWorkspace {
        name: Some(WorkspaceName::new(name).expect("a name")),
        ..asking("fix links")
    };
    let mut hub = hub(vec![], &["kp/used"], vec![clone("/git/kp/main", PLATFORM)]);
    hears(&mut hub, kp_on(&[DOCS]));

    assert_eq!(
        refused(&mut hub, asking("fix the")),
        StartWorkspaceError::NoName
    );
    assert_eq!(
        refused(&mut hub, called("used")),
        StartWorkspaceError::NameTaken {
            workspace: at("kp/used")
        }
    );
    assert_eq!(
        refused(&mut hub, called("docs")),
        StartWorkspaceError::PathTaken {
            path: "/git/kp/docs".into()
        }
    );
    assert_eq!(
        refused(
            &mut hub,
            StartWorkspace {
                folders: vec![FolderName::new("docs").expect("a folder")],
                ..asking("fix links")
            }
        ),
        StartWorkspaceError::InCheckout {
            path: "/git/kp/docs".into()
        }
    );
}

#[test]
fn two_repositories_whose_clones_would_have_one_directory_are_refused() {
    let mut hub = hub(vec![], &[], vec![]);
    hears(
        &mut hub,
        kp_on(&["github.com/acme/.github", "github.com/acme/github"]),
    );

    assert_eq!(
        refused(&mut hub, asking("fix links")),
        StartWorkspaceError::SameDirectory {
            name: "github".into()
        }
    );
}

#[test]
fn a_workspace_takes_the_default_set_when_no_repository_is_named() {
    let touched = |default_set: &[&str], named: &[&str]| {
        let docs = clone("/git/kp/docs", DOCS);
        let mut hub = hub(vec![], &[], vec![clone("/git/kp/main", PLATFORM), docs]);
        hears(
            &mut hub,
            Input::ProjectsStated {
                elsewhere: BTreeMap::new(),
                projects: vec![HubProject {
                    codes: BTreeMap::new(),
                    name: kp(),
                    aliases: BTreeSet::new(),
                    directory: Some("/git/kp".into()),
                    repositories: BTreeSet::new(),
                    default_repositories: default_set
                        .iter()
                        .map(|text| text.parse().expect("a repository"))
                        .collect(),
                }],
            },
        );
        match hears(&mut hub, start_on(ID, named)).as_slice() {
            [Output::ReadTaken { clones, .. }] => clones.clone(),
            other => panic!("not started: {other:?}"),
        }
    };
    let (platform, docs) = (Path::new("/git/kp/main"), Path::new("/git/kp/docs"));

    assert_eq!(touched(&[DOCS], &[]), [docs]);
    assert_eq!(
        touched(&[DOCS, "git@github.com:acme/docs.git"], &[]),
        [docs],
        "a repository that is named twice is one"
    );
    assert_eq!(touched(&[DOCS], &[PLATFORM]), [platform]);
    assert_eq!(touched(&[], &[]), [docs, platform]);
}

#[test]
fn a_repository_that_is_in_the_default_set_alone_is_cloned_from_the_url_there() {
    let mut hub = hub_with_a_clone();
    let port = "ssh://git@github.com:2222/acme/docs.git";
    hears(
        &mut hub,
        Input::ProjectsStated {
            elsewhere: BTreeMap::new(),
            projects: vec![HubProject {
                codes: BTreeMap::new(),
                name: kp(),
                aliases: BTreeSet::new(),
                directory: Some("/git/kp".into()),
                repositories: BTreeSet::new(),
                default_repositories: BTreeSet::from([port.parse().expect("a repository")]),
            }],
        },
    );

    assert_eq!(
        ask(&mut hub, asking("fix links")),
        [Output::Clone {
            url: url(port),
            path: "/git/kp/docs".into(),
        }]
    );
}

/// What `/git/kp/main` has for whoever asks for a proposal.
fn thinking_of(input: &str) -> ProposeWorkspace {
    ProposeWorkspace {
        project: kp(),
        folders: vec![],
        input: input.into(),
        name: None,
        branch: None,
        repositories: vec![],
        base: None,
        ask: AskForge::IfOn,
    }
}

/// What `asked` is answered with, with `branches` in the clone at `/git/kp/main`.
fn answered(
    hub: &mut Workspaces,
    asked: ProposeWorkspace,
    branches: &[&str],
) -> Result<Proposals, StartWorkspaceError> {
    let request = Request::Propose(asked);
    let mut outputs = hears(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    // Once more when one is found that is to be compared.
    while let [Output::ReadTaken { .. }] = outputs.as_slice() {
        outputs = hears(hub, taken(&[("/git/kp/main", branches)], &["main"]));
    }
    match outputs.as_slice() {
        [
            Output::Answer {
                answer: Answer::Proposed(proposed),
                ..
            },
        ] => proposed.clone(),
        other => panic!("nothing proposed: {other:?}"),
    }
}

/// The proposals alone of what `asked` is answered with.
fn proposals(
    hub: &mut Workspaces,
    asked: ProposeWorkspace,
    branches: &[&str],
) -> Result<Vec<Proposal>, StartWorkspaceError> {
    answered(hub, asked, branches).map(|it| it.proposals)
}

fn new_workspace(address: &str, on: &str) -> Proposal {
    Proposal::New {
        workspace: at(address),
        branch: branch(on),
        repositories: vec![repository(PLATFORM)],
        to_clone: vec![],
        starts_from: vec![],
    }
}

fn open(address: &str) -> Proposal {
    Proposal::Open {
        workspace: at(address),
        branch: None,
    }
}

#[test]
fn a_name_is_a_new_workspace_on_a_branch_of_that_name() {
    let mut hub = hub_with_a_clone();

    for (input, address, on) in [
        (
            "partition metrics",
            "kp/partition-metrics",
            "partition-metrics",
        ),
        (
            "fix/offset-overflow",
            "kp/offset-overflow",
            "fix/offset-overflow",
        ),
    ] {
        assert_eq!(
            proposals(&mut hub, thinking_of(input), &["main"]),
            Ok(vec![new_workspace(address, on)]),
            "{input}"
        );
    }
}

#[test]
fn what_is_proposed_is_what_is_started_and_not_a_second_time() {
    let mut hub = hub_with_a_clone();
    let asked = StartWorkspace {
        name: Some("partition-metrics".parse().expect("a name")),
        branch: Some(StartOn::New {
            branch: branch("partition-metrics"),
        }),
        repositories: vec![repository(PLATFORM)],
        ..asking("partition metrics")
    };

    let made = placed(&mut hub, asked.clone(), &["main"], &["main"]).expect("started");

    assert_eq!(made.parts().address, at("kp/partition-metrics"));
    assert_eq!(
        made.parts().repositories[0].branches,
        [branch("partition-metrics")]
    );
    assert_eq!(made.parts().title.as_str(), "partition metrics");
    hears(
        &mut hub,
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
    );
    hears(
        &mut hub,
        Input::WorktreesMade {
            id: ID,
            made: Ok(()),
        },
    );
    hears(
        &mut hub,
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
    );
    assert_eq!(
        placed(&mut hub, asked, &["main", "partition-metrics"], &["main"]),
        Err(StartWorkspaceError::BranchTaken {
            branch: branch("partition-metrics")
        })
    );
}

#[test]
fn a_branch_that_is_there_is_checked_out_as_it_is() {
    let mut hub = hub_with_a_clone();
    let branches = ["main", "fix/offset-overflow"];

    let proposed = proposals(&mut hub, thinking_of("fix/offset-overflow"), &branches);

    assert_eq!(
        proposed,
        Ok(vec![
            Proposal::Checkout {
                workspace: at("kp/offset-overflow"),
                branch: branch("fix/offset-overflow"),
                repositories: vec![repository(PLATFORM)],
                to_clone: vec![],
                stands: vec![],
            },
            new_workspace("kp/offset-overflow-2", "fix/offset-overflow-2"),
        ])
    );
    let asked = StartWorkspace {
        branch: Some(StartOn::Existing {
            branch: branch("fix/offset-overflow"),
        }),
        base: Some(branch("main")),
        ..asking("fix/offset-overflow")
    };
    ask(&mut hub, asked);
    hears(&mut hub, taken(&[("/git/kp/main", &branches)], &["main"]));
    let outputs = hears(
        &mut hub,
        Input::Saved {
            id: ID,
            saved: Ok(()),
        },
    );
    let made = outputs.iter().find_map(|output| match output {
        Output::MakeWorktrees { worktrees, .. } => Some(worktrees),
        _ => None,
    });
    assert_eq!(
        made.expect("worktrees")[..],
        [WorktreeToMake {
            clone: "/git/kp/main".into(),
            path: "/git/kp/offset-overflow".into(),
            branch: branch("fix/offset-overflow"),
            start: BranchStart::Existing,
            at_path: AtPath::Nothing,
        }]
    );
}

#[test]
fn what_was_taken_since_it_was_proposed_is_refused_and_nothing_is_kept() {
    let mut hub = hub_with_a_clone();
    let main = ["main"];
    let proposed = proposals(&mut hub, thinking_of("login"), &main);
    assert_eq!(proposed, Ok(vec![new_workspace("kp/login", "login")]));
    let asked = StartWorkspace {
        name: Some("login".parse().expect("a name")),
        branch: Some(StartOn::New {
            branch: branch("login"),
        }),
        ..asking("login")
    };

    let with_the_branch = placed(&mut hub, asked.clone(), &["main", "login"], &main);
    let with_the_directory = placed(&mut hub, asked, &main, &["main", "login"]);

    let branch_taken = StartWorkspaceError::BranchTaken {
        branch: branch("login"),
    };
    assert_eq!(with_the_branch, Err(branch_taken));
    let path_taken = StartWorkspaceError::PathTaken {
        path: "/git/kp/login".into(),
    };
    assert_eq!(with_the_directory, Err(path_taken));
    assert_eq!(hub.of_project(&kp()).count(), 0);
}

#[test]
fn a_branch_that_no_repository_has_is_not_checked_out() {
    let asked = StartWorkspace {
        branch: Some(StartOn::Existing {
            branch: branch("gone"),
        }),
        ..asking("gone")
    };

    assert_eq!(
        placed(&mut hub_with_a_clone(), asked, &["main"], &["main"]),
        Err(StartWorkspaceError::NoBranch {
            branch: branch("gone")
        })
    );
}

#[test]
fn a_branch_that_is_checked_out_is_opened_where_it_is() {
    let on_branch = |path: &str, on: &str| FoundWorktree {
        branch: Some(branch(on)),
        kind: WorktreeKind::Linked,
        ..clone(path, PLATFORM)
    };
    let mut hub = hub(
        vec![kept("kp/authz", "authz", &["feat/authz"])],
        &[],
        vec![
            clone("/git/kp/main", PLATFORM),
            on_branch("/git/kp/authz", "feat/authz"),
            on_branch("/git/kp/by-hand", "feat/by-hand"),
        ],
    );
    let branches = ["main", "feat/authz", "feat/by-hand"];

    let of_workspace = proposals(&mut hub, thinking_of("feat/authz"), &branches).expect("proposed");
    let by_hand = proposals(&mut hub, thinking_of("feat/by-hand"), &branches).expect("proposed");

    // The workspace is also called after the branch, and is offered once.
    assert_eq!(
        of_workspace,
        [
            Proposal::Open {
                workspace: at("kp/authz"),
                branch: Some(branch("feat/authz")),
            },
            new_workspace("kp/authz-2", "feat/authz-2"),
        ]
    );
    assert_eq!(
        by_hand[0],
        Proposal::CheckedOutAt {
            branch: branch("feat/by-hand"),
            path: "/git/kp/by-hand".into(),
        }
    );
    let twice = StartWorkspace {
        branch: Some(StartOn::Existing {
            branch: branch("feat/by-hand"),
        }),
        ..asking("feat/by-hand")
    };
    assert_eq!(
        placed(&mut hub, twice, &branches, &["main"]),
        Err(StartWorkspaceError::BranchElsewhere {
            branch: branch("feat/by-hand"),
            path: "/git/kp/by-hand".into(),
        })
    );
}

#[test]
fn a_branch_that_git_has_checked_out_anywhere_is_not_checked_out_once_more() {
    let docs = "/git/kp/docs";
    let mut hub = hub(
        vec![],
        &[],
        vec![clone("/git/kp/main", PLATFORM), clone(docs, DOCS)],
    );
    let both = ["main", "feat/away"];
    // Of the two repositories that have the branch, one has it checked out, and that in no project.
    let taken = Taken {
        checked_out: [(
            docs.into(),
            [(branch("feat/away"), "/home/me/away".into())].into(),
        )]
        .into(),
        ..names_taken(&[("/git/kp/main", &both), (docs, &both)], &[])
    };
    let answers = |hub: &mut Workspaces, request: Request| {
        hears(
            hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request,
            },
        );
        let taken = Ok(taken.clone());
        hears(hub, Input::TakenRead { id: ID, taken })
    };
    let on_it = StartWorkspace {
        branch: Some(StartOn::Existing {
            branch: branch("feat/away"),
        }),
        ..asking("feat/away")
    };

    let proposed = answers(&mut hub, Request::Propose(thinking_of("feat/away")));
    let started = answers(&mut hub, Request::Start(on_it));

    let [
        Output::Answer {
            answer: Answer::Proposed(Ok(proposed)),
            ..
        },
    ] = proposed.as_slice()
    else {
        panic!("nothing proposed: {proposed:?}");
    };
    assert_eq!(
        proposed.proposals[0],
        Proposal::CheckedOutAt {
            branch: branch("feat/away"),
            path: "/home/me/away".into(),
        }
    );
    assert_eq!(
        started,
        [Output::Answer {
            id: ID,
            answer: Answer::Started(Err(StartWorkspaceError::BranchElsewhere {
                branch: branch("feat/away"),
                path: "/home/me/away".into(),
            })),
        }]
    );
}

#[test]
fn a_proposal_says_how_the_branch_stands_that_it_starts_from_or_checks_out() {
    let mut hub = hub_with_a_clone();
    let asked = ProposeWorkspace {
        base: Some(branch("release/0.19")),
        ..thinking_of("offset")
    };
    let behind = Standing::Both {
        ahead: 0,
        behind: 3,
    };
    let in_platform = |name: &str| BranchIn {
        repository: repository(PLATFORM),
        branch: branch(name),
        standing: behind,
    };
    let request = Request::Propose(asked);
    let mut outputs = hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    let mut compared = Vec::new();
    // What is compared is only what was asked for.
    while let [Output::ReadTaken { compare, .. }] = outputs.as_slice() {
        let main = "/git/kp/main";
        let taken = Taken {
            standings: [(
                main.into(),
                compare.iter().map(|it| (it.clone(), behind)).collect(),
            )]
            .into(),
            ..names_taken(&[(main, &["main", "release/0.19", "fix/offset-a"])], &[])
        };
        compared.push(compare.iter().map(ToString::to_string).collect::<Vec<_>>());
        let taken = Ok(taken);
        outputs = hears(&mut hub, Input::TakenRead { id: ID, taken });
    }

    let [
        Output::Answer {
            answer: Answer::Proposed(Ok(proposed)),
            ..
        },
    ] = outputs.as_slice()
    else {
        panic!("nothing proposed: {outputs:?}");
    };
    assert_eq!(
        compared,
        [
            vec!["offset", "release/0.19"],
            vec!["fix/offset-a", "offset", "release/0.19"]
        ]
    );
    assert_eq!(
        proposed.proposals,
        [
            Proposal::New {
                workspace: at("kp/offset"),
                branch: branch("offset"),
                repositories: vec![repository(PLATFORM)],
                to_clone: vec![],
                starts_from: vec![in_platform("release/0.19")],
            },
            Proposal::Checkout {
                workspace: at("kp/offset-a"),
                branch: branch("fix/offset-a"),
                repositories: vec![repository(PLATFORM)],
                to_clone: vec![],
                stands: vec![in_platform("fix/offset-a")],
            },
        ]
    );
}

#[test]
fn a_word_that_git_takes_for_no_branch_is_refused_and_made_into_no_other() {
    let mut hub = hub_with_a_clone();

    for input in ["-lead", "a..b", "x.lock", "HEAD"] {
        let refused = proposals(&mut hub, thinking_of(input), &["main"]);
        assert!(
            matches!(&refused, Err(StartWorkspaceError::NoBranchName { .. })),
            "{input}: {refused:?}"
        );
    }
    let with_a_branch = ProposeWorkspace {
        branch: Some(branch("fix/two")),
        ..thinking_of("a..b")
    };
    assert_eq!(
        proposals(&mut hub, with_a_branch, &["main"]),
        Ok(vec![new_workspace("kp/a-b", "fix/two")])
    );
}

#[test]
fn a_workspace_that_is_there_is_offered_before_another_with_a_number() {
    let there = kept("kp/authz", "authz", &["authz"]);
    let mut hub = hub(vec![there], &[], vec![clone("/git/kp/main", PLATFORM)]);

    assert_eq!(
        proposals(&mut hub, thinking_of("authz"), &["main"]),
        Ok(vec![
            open("kp/authz"),
            new_workspace("kp/authz-2", "authz-2")
        ])
    );
    let called = ProposeWorkspace {
        name: Some("authz".parse().expect("a name")),
        ..thinking_of("log in")
    };
    assert_eq!(
        proposals(&mut hub, called, &["main"]),
        Ok(vec![open("kp/authz")])
    );
}

#[test]
fn what_my_words_are_a_part_of_is_offered_up_to_three_in_all() {
    let there = kept("kp/offset-reset", "offset-reset", &["offset-reset"]);
    let mut hub = hub(vec![there], &[], vec![clone("/git/kp/main", PLATFORM)]);
    let branches = ["main", "fix/offset-a", "fix/offset-b"];

    let proposed = proposals(&mut hub, thinking_of("offset"), &branches).expect("proposed");

    assert_eq!(
        proposed,
        [
            new_workspace("kp/offset", "offset"),
            open("kp/offset-reset"),
            Proposal::Checkout {
                workspace: at("kp/offset-a"),
                branch: branch("fix/offset-a"),
                repositories: vec![repository(PLATFORM)],
                to_clone: vec![],
                stands: vec![],
            },
        ]
    );
}

#[test]
fn what_is_only_like_my_words_comes_with_why_those_come_to_nothing() {
    let like = Proposal::Checkout {
        workspace: at("kp/offset"),
        branch: branch("hotfix/offset"),
        repositories: vec![repository(PLATFORM)],
        to_clone: vec![],
        stands: vec![],
    };
    let in_the_way = StartWorkspaceError::BranchInTheWay {
        branch: branch("fix/offset"),
        other: branch("fix"),
    };
    let there = kept("kp/offset-reset", "offset-reset", &["offset-reset"]);
    let on_a_typo = ProposeWorkspace {
        base: Some(branch("relase/0.19")),
        ..thinking_of("offset")
    };

    let of_a_branch = answered(
        &mut hub_with_a_clone(),
        thinking_of("fix/offset"),
        &["main", "fix", "hotfix/offset"],
    );
    let of_a_base = answered(
        &mut hub(vec![there], &[], vec![clone("/git/kp/main", PLATFORM)]),
        on_a_typo,
        &["main"],
    )
    .expect("proposed");
    let of_a_new_one = answered(
        &mut hub_with_a_clone(),
        thinking_of("offset"),
        &["main", "hotfix/offset"],
    )
    .expect("proposed");

    assert_eq!(
        of_a_branch,
        Ok(Proposals {
            proposals: vec![like],
            refused: Some(Box::new(in_the_way)),
        })
    );
    assert_eq!(of_a_base.proposals, [open("kp/offset-reset")]);
    assert!(of_a_base.refused.is_some());
    assert_eq!(of_a_new_one.refused, None);
}

#[test]
fn a_name_and_a_branch_that_i_set_come_before_what_is_made_of_my_words() {
    let set = ProposeWorkspace {
        name: Some("metrics".parse().expect("a name")),
        branch: Some(branch("feat/lag")),
        ..thinking_of("partition metrics")
    };

    assert_eq!(
        proposals(&mut hub_with_a_clone(), set, &["main"]),
        Ok(vec![new_workspace("kp/metrics", "feat/lag")])
    );
}

#[test]
fn nothing_is_proposed_for_no_words() {
    let mut hub = hub_with_a_clone();

    assert_eq!(
        proposals(&mut hub, thinking_of("  "), &["main"]),
        Ok(vec![])
    );
}

#[test]
fn a_proposal_waits_for_no_workspace_that_is_being_made() {
    let mut hub = hub_with_a_clone();
    ask(&mut hub, asking("Fix the inbox"));
    let request = Request::Propose(thinking_of("metrics"));
    let id = RequestId::new(2);

    let outputs = hears(
        &mut hub,
        Input::Asked {
            id,
            asked_by: AskedBy::Me,
            request,
        },
    );

    assert!(
        matches!(outputs.as_slice(), [Output::ReadTaken { id: of, .. }] if *of == id),
        "{outputs:?}"
    );
}

#[test]
fn the_branches_of_a_folder_of_a_release_start_from_its_branch() {
    let mut hub = hub_with_a_clone();
    let mut listed = |folder: &str, branches: &[&str]| {
        let request = Request::ListBranches(ListBranches {
            project: kp(),
            folders: vec![FolderName::new(folder).expect("a folder")],
        });
        hears(
            &mut hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request,
            },
        );
        let outputs = hears(&mut hub, taken(&[("/git/kp/main", branches)], &[]));
        match outputs.as_slice() {
            [
                Output::Answer {
                    answer: Answer::Branches(Ok(listed)),
                    ..
                },
            ] => listed.clone(),
            other => panic!("not listed: {other:?}"),
        }
    };

    let BranchesToStartFrom { repositories, base } = listed("0.19", &["main", "release/0.19"]);

    assert_eq!(base, Some(branch("release/0.19")));
    assert_eq!(repositories.len(), 1);
    assert_eq!(repositories[0].repository, repository(PLATFORM));
    assert!(repositories[0].branches.contains(&branch("main")));
    assert_eq!(listed("0.20", &["main", "release/0.19"]).base, None);
    assert_eq!(listed("ideas", &["main", "release/0.19"]).base, None);
}
