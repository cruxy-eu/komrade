//! Repositories that join a workspace, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{
    AskedBy, BranchName, NamedRepository, ProjectName, RemoteUrl, Repository, WorkspaceAddress,
};
use komrade_workspaces::{
    AddRepository, AddRepositoryError, Answer, AtPath, BranchNaming, BranchStart, FirstSession,
    FoundCheckouts, FoundWorktree, HubProject, IfOneFails, Input, KeptWorkspaces, Layout,
    MakeCloneError, MakeWorktreeError, Output, RemoveWorktreeError, Request, RequestId,
    StartWorkspaceError, TakeBackError, Taken, Unfinished, Workspace, WorkspaceDir,
    WorkspaceRepository, WorkspaceTitle, Workspaces, WorkspacesEvent, WorktreeKind, WorktreeToMake,
    WorktreesNotMade,
};
use komrade_workspaces_conformance::{a_workspace, changed};

const PLATFORM: &str = "github.com/acme/platform";
const DOCS: &str = "github.com/acme/docs";
/// The project has it, and the machine has no clone of it.
const WIDGETS: &str = "github.com/acme/widgets";
const LINKS: &str = "/git/kp/fix-links";
const ID: RequestId = RequestId::new(1);
const SECOND: RequestId = RequestId::new(2);

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_900_000_000, 0).expect("a moment")
}

fn kp() -> ProjectName {
    "kp".parse().expect("a project name")
}

fn at_links() -> WorkspaceAddress {
    "kp/fix-links".parse().expect("an address")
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

fn touched(of: &str, base: Option<&str>) -> WorkspaceRepository {
    WorkspaceRepository {
        repository: repository(of),
        branches: vec![branch("fix/links")],
        base: base.map(branch),
    }
}

/// `kp/fix-links` on `repositories`, whose worktrees are in its directory.
fn links(repositories: Vec<WorkspaceRepository>) -> Workspace {
    a_workspace("kp/fix-links", |it| {
        it.layout = Layout::HoldsWorktrees;
        it.title = WorkspaceTitle::new("fix links").expect("a title");
        it.prompt = Some("fix links".into());
        it.first_session = Some(FirstSession::Shell);
        it.repositories = repositories;
        it.placed_at = Some(now());
    })
}

/// `kp/fix-links` on the platform.
fn on_the_platform() -> Workspace {
    links(vec![touched(PLATFORM, None)])
}

/// The same while the docs join it.
fn while_the_docs_join() -> Workspace {
    changed(
        links(vec![touched(PLATFORM, None), touched(DOCS, None)]),
        |it| {
            it.unfinished = Some(Unfinished::Adding {
                repository: repository(DOCS),
            })
        },
    )
}

/// The hub of a daemon, and what is in the directory of its project, which each search finds.
struct Machine {
    hub: Workspaces,
    disk: Vec<FoundWorktree>,
    /// The branches of every clone.
    branches: Vec<&'static str>,
    /// The names in the directory of the workspace.
    entries: Vec<&'static str>,
}

impl Machine {
    /// With `kept`, the clones of the platform and of the docs, and the worktree of the platform.
    fn with(kept: Workspace) -> Self {
        Self::with_all(vec![kept])
    }

    fn with_all(kept: Vec<Workspace>) -> Self {
        let laptop = "laptop".parse().expect("a machine name");
        let mut machine = Self {
            hub: Workspaces::new(laptop, BranchNaming::default()),
            disk: vec![
                found("/git/kp/docs", DOCS, "main", WorktreeKind::Clone),
                found("/git/kp/main", PLATFORM, "main", WorktreeKind::Clone),
                found(
                    "/git/kp/fix-links/platform",
                    PLATFORM,
                    "fix/links",
                    WorktreeKind::Linked,
                ),
            ],
            branches: vec!["main"],
            entries: vec!["platform"],
        };
        let named = WIDGETS.parse::<NamedRepository>().expect("a repository");
        let project = HubProject {
            codes: BTreeMap::new(),
            name: kp(),
            aliases: BTreeSet::new(),
            directory: Some("/git/kp".into()),
            repositories: BTreeSet::from([named]),
            default_repositories: BTreeSet::new(),
        };
        machine.hears(Input::ProjectsStated {
            elsewhere: BTreeMap::new(),
            projects: vec![project],
        });
        machine.hears(Input::Loaded {
            project: kp(),
            loaded: Ok(KeptWorkspaces {
                workspaces: kept,
                retired: BTreeSet::new(),
                ..KeptWorkspaces::default()
            }),
        });
        machine.search();
        machine
    }

    fn search(&mut self) -> Vec<Output> {
        self.hears(Input::Found {
            directory: "/git/kp".into(),
            checkouts: FoundCheckouts {
                worktrees: self.disk.clone(),
                ..FoundCheckouts::default()
            },
        })
    }

    /// What follows from `input`, but for the tree and for a search, which finds what is on the disk.
    fn hears(&mut self, input: Input) -> Vec<Output> {
        let mut follows = Vec::new();
        for output in self.hub.handle(input, now()) {
            match output {
                Output::Emit(WorkspacesEvent::TreeStated { .. }) | Output::SearchOutside => {}
                Output::Search { .. } => follows.extend(self.search()),
                other => follows.push(other),
            }
        }
        follows
    }

    fn add(&mut self, id: RequestId, of: &str) -> Vec<Output> {
        let request = Request::AddRepository(AddRepository {
            workspace: at_links(),
            repository: repository(of),
        });
        self.hears(Input::Asked {
            id,
            asked_by: AskedBy::Me,
            request,
        })
    }

    fn saved(&mut self) -> Vec<Output> {
        let saved = Ok(());
        self.hears(Input::Saved { id: ID, saved })
    }

    /// What was read of the one clone of `reading`.
    fn taken(&mut self, reading: &[Output]) -> Vec<Output> {
        let [Output::ReadTaken { id, clones, .. }] = reading else {
            panic!("nothing is read: {reading:?}");
        };
        let branches: BTreeSet<_> = self.branches.iter().copied().map(branch).collect();
        let of_each = clones.iter().map(|clone| (clone.clone(), branches.clone()));
        let taken = Taken {
            branches: of_each.collect(),
            entries: self.entries.iter().map(ToString::to_string).collect(),
            ..Taken::default()
        };
        self.hears(Input::TakenRead {
            id: *id,
            taken: Ok(taken),
        })
    }

    fn made(&mut self, made: Result<(), WorktreesNotMade>) -> Vec<Output> {
        self.hears(Input::WorktreesMade { id: ID, made })
    }

    /// Answers whatever `outputs` ask as a machine on which everything goes well, and returns every answer.
    fn goes_on(&mut self, outputs: Vec<Output>) -> Vec<(RequestId, Answer)> {
        let mut answers = Vec::new();
        let mut asked = outputs;
        while !asked.is_empty() {
            for output in std::mem::take(&mut asked) {
                asked.extend(match output {
                    Output::Answer { id, answer } => {
                        answers.push((id, answer));
                        Vec::new()
                    }
                    Output::ReadTaken { .. } => self.taken(&[output]),
                    Output::Save { id, .. } => self.hears(Input::Saved { id, saved: Ok(()) }),
                    Output::MakeWorktrees { id, .. } => {
                        self.hears(Input::WorktreesMade { id, made: Ok(()) })
                    }
                    other => panic!("nobody asked for that: {other:?}"),
                });
            }
        }
        answers
    }

    /// Why `of` is not added, when nothing is kept or made before that is said.
    fn refuses(&mut self, of: &str) -> AddRepositoryError {
        let mut outputs = self.add(ID, of);
        if let [Output::ReadTaken { .. }] = outputs.as_slice() {
            outputs = self.taken(&outputs);
        }
        match <[Output; 1]>::try_from(outputs) {
            Ok(
                [
                    Output::Answer {
                        answer: Answer::RepositoryAdded(Err(error)),
                        ..
                    },
                ],
            ) => error,
            other => panic!("not refused at once: {other:?}"),
        }
    }

    fn kept(&self) -> Workspace {
        let project = kp();
        let mut kept = self.hub.of_project(&project);
        kept.next().cloned().expect("the workspace")
    }

    /// The names of the repositories that can join the workspace.
    fn can_join(&self) -> Vec<String> {
        let listed = self.hub.listed(&self.kept());
        let names = listed.can_join.iter().map(|it| it.name().to_owned());
        names.collect()
    }
}

fn added(answer: Result<Workspace, AddRepositoryError>) -> Output {
    Output::Answer {
        id: ID,
        answer: Answer::RepositoryAdded(answer),
    }
}

fn save(workspace: Workspace) -> Output {
    Output::Save { id: ID, workspace }
}

fn docs_from(start: BranchStart) -> WorktreeToMake {
    WorktreeToMake {
        clone: "/git/kp/docs".into(),
        path: "/git/kp/fix-links/docs".into(),
        branch: branch("fix/links"),
        start,
        at_path: AtPath::Nothing,
    }
}

fn refused(error: StartWorkspaceError) -> AddRepositoryError {
    AddRepositoryError::Refused {
        error: Box::new(error),
    }
}

#[test]
fn a_repository_that_joins_gets_one_worktree_next_to_the_others_and_starts_no_session() {
    let mut machine = Machine::with(on_the_platform());
    let could_join = machine.can_join();

    let reading = machine.add(ID, DOCS);
    let extending = machine.taken(&reading);
    let making = machine.saved();
    let keeping = machine.made(Ok(()));
    let done = machine.saved();

    assert_eq!(could_join, ["docs", "widgets"]);
    assert_eq!(
        reading,
        [Output::ReadTaken {
            id: ID,
            clones: vec!["/git/kp/docs".into()],
            folder: LINKS.into(),
            compare: BTreeSet::new(),
        }]
    );
    assert_eq!(extending, [save(while_the_docs_join())]);
    assert_eq!(
        making,
        [Output::MakeWorktrees {
            id: ID,
            worktrees: vec![docs_from(BranchStart::DefaultBranch)],
            if_one_fails: IfOneFails::TakeBack {
                within: "/git/kp".into(),
                directory_above: None,
            },
        }]
    );
    let with_docs = links(vec![touched(PLATFORM, None), touched(DOCS, None)]);
    assert_eq!(keeping, [save(with_docs.clone())]);
    // An event that it was made would start its first session again.
    assert_eq!(done, [added(Ok(with_docs))]);
    assert_eq!(machine.can_join(), ["widgets"]);
}

#[test]
fn the_new_worktree_is_on_the_branch_that_is_there_or_on_a_new_one_from_the_base_of_the_others() {
    let on = |base: Option<&str>, branches: &[&'static str]| {
        let mut machine = Machine::with(links(vec![touched(PLATFORM, base)]));
        machine.branches = branches.to_vec();
        let reading = machine.add(ID, DOCS);
        let extending = machine.taken(&reading);
        let making = machine.saved();
        let kept = match extending.as_slice() {
            [Output::Save { workspace, .. }] => workspace.parts().repositories[1].base.clone(),
            other => panic!("not kept: {other:?}"),
        };
        match making.as_slice() {
            [Output::MakeWorktrees { worktrees, .. }] => (worktrees[0].start.clone(), kept),
            other => panic!("not made: {other:?}"),
        }
    };
    let release = || branch("release");

    assert_eq!(
        on(Some("release"), &["main", "release", "fix/links"]),
        (BranchStart::Existing, None)
    );
    assert_eq!(
        on(Some("release"), &["main", "release"]),
        (BranchStart::Branch { base: release() }, Some(release()))
    );
    assert_eq!(
        on(Some("release"), &["main"]),
        (BranchStart::DefaultBranch, None),
        "the docs have no such branch"
    );
}

#[test]
fn a_branch_that_another_worktree_has_is_refused_with_where_that_is() {
    let mut machine = Machine::with(on_the_platform());
    let elsewhere = "/git/kp/links-of-the-docs";
    machine
        .disk
        .push(found(elsewhere, DOCS, "fix/links", WorktreeKind::Linked));
    machine.branches.push("fix/links");
    machine.search();

    let error = machine.refuses(DOCS);

    let checked_out = StartWorkspaceError::BranchElsewhere {
        branch: branch("fix/links"),
        path: elsewhere.into(),
    };
    assert_eq!(error, refused(checked_out));
    assert_eq!(machine.kept(), on_the_platform());
}

#[test]
fn what_is_in_the_place_of_the_new_worktree_is_left_alone_whatever_its_case() {
    for in_the_way in ["docs", "Docs"] {
        let mut machine = Machine::with(on_the_platform());
        machine.entries.push(in_the_way);

        let taken = AddRepositoryError::PathTaken {
            path: "/git/kp/fix-links/docs".into(),
        };
        assert_eq!(machine.refuses(DOCS), taken, "{in_the_way}");
        assert_eq!(machine.kept(), on_the_platform());
    }
}

#[test]
fn a_repository_with_no_clone_is_cloned_once_for_two_that_ask_and_the_second_is_told_it_is_there() {
    let mut machine = Machine::with(on_the_platform());

    let cloning = machine.add(ID, WIDGETS);
    let waits = machine.add(SECOND, WIDGETS);
    let widgets = "/git/kp/widgets";
    machine
        .disk
        .push(found(widgets, WIDGETS, "main", WorktreeKind::Clone));
    let cloned = machine.hears(Input::Cloned {
        path: widgets.into(),
        cloned: Ok(Some(branch("main"))),
    });
    let answers = machine.goes_on(cloned);

    assert_eq!(
        cloning,
        [Output::Clone {
            url: "git@github.com:acme/widgets.git".parse().expect("a URL"),
            path: PathBuf::from(widgets),
        }]
    );
    assert_eq!(waits, []);
    let with_widgets = links(vec![touched(PLATFORM, None), touched(WIDGETS, None)]);
    let has_it = AddRepositoryError::HasRepository {
        workspace: at_links(),
        repository: Box::new(repository(WIDGETS)),
    };
    assert_eq!(
        answers,
        [
            (ID, Answer::RepositoryAdded(Ok(with_widgets))),
            (SECOND, Answer::RepositoryAdded(Err(has_it))),
        ]
    );
}

#[test]
fn two_repositories_that_join_at_once_both_do() {
    let mut machine = Machine::with(on_the_platform());
    let web = "/git/kp/widgets";
    machine
        .disk
        .push(found(web, WIDGETS, "main", WorktreeKind::Clone));
    machine.search();

    let first = machine.add(ID, DOCS);
    let waits = machine.add(SECOND, WIDGETS);
    let answers = machine.goes_on(first);

    assert_eq!(waits, []);
    assert!(
        answers
            .iter()
            .all(|(_, answer)| matches!(answer, Answer::RepositoryAdded(Ok(_)))),
        "{answers:?}"
    );
    let all = vec![
        touched(PLATFORM, None),
        touched(DOCS, None),
        touched(WIDGETS, None),
    ];
    assert_eq!(machine.kept(), links(all));
    assert_eq!(machine.can_join(), Vec::<String>::new());
}

#[test]
fn a_clone_that_is_not_made_adds_nothing() {
    let mut machine = Machine::with(on_the_platform());
    machine.add(ID, WIDGETS);
    let error = MakeCloneError::KeyRefused {
        url: "git@github.com:acme/widgets.git".into(),
        reason: "Permission denied (publickey).".into(),
    };

    let answered = machine.hears(Input::Cloned {
        path: "/git/kp/widgets".into(),
        cloned: Err(error.clone()),
    });

    let not_cloned = StartWorkspaceError::NotCloned {
        machine: "laptop".parse().expect("a machine name"),
        error,
    };
    assert_eq!(answered, [added(Err(refused(not_cloned)))]);
    assert_eq!(machine.kept(), on_the_platform());
    assert_eq!(machine.can_join(), ["docs", "widgets"]);
}

#[test]
fn one_that_was_cut_off_is_made_by_the_next_daemon_and_one_that_i_removed_by_hand_is_not() {
    let mut machine = Machine::with(while_the_docs_join());
    // I removed the worktree of the platform.
    machine
        .disk
        .retain(|it| it.path != Path::new("/git/kp/fix-links/platform"));
    machine.search();
    let unfinished: Vec<_> = machine
        .hub
        .unfinished()
        .map(|it| it.parts().address.clone())
        .collect();
    let could_join = machine.can_join();

    let request = Request::Finish {
        workspace: at_links(),
    };
    let reading = machine.hears(Input::Asked {
        id: ID,
        asked_by: AskedBy::Me,
        request,
    });
    let making = machine.taken(&reading);
    let answers = machine.goes_on(making.clone());

    assert_eq!(unfinished, [at_links()]);
    assert_eq!(could_join, Vec::<String>::new(), "it is being made");
    assert_eq!(
        making,
        [Output::MakeWorktrees {
            id: ID,
            worktrees: vec![docs_from(BranchStart::DefaultBranch)],
            if_one_fails: IfOneFails::Keep,
        }]
    );
    let with_docs = links(vec![touched(PLATFORM, None), touched(DOCS, None)]);
    assert_eq!(answers, [(ID, Answer::RepositoryAdded(Ok(with_docs)))]);
}

fn not_made() -> MakeWorktreeError {
    MakeWorktreeError::NotMade {
        path: "/git/kp/fix-links/docs".into(),
        reason: "the disk is full".into(),
    }
}

/// The docs are being made next to the platform.
fn making_the_docs() -> Machine {
    let mut machine = Machine::with(on_the_platform());
    let reading = machine.add(ID, DOCS);
    machine.taken(&reading);
    let making = machine.saved();
    assert!(
        matches!(making.as_slice(), [Output::MakeWorktrees { .. }]),
        "{making:?}"
    );
    machine
}

#[test]
fn a_worktree_that_is_not_made_leaves_the_workspace_as_it_was() {
    let mut machine = making_the_docs();

    let keeping = machine.made(Err(WorktreesNotMade {
        error: not_made(),
        left: vec![],
    }));
    let answered = machine.saved();

    assert_eq!(keeping, [save(on_the_platform())]);
    assert_eq!(
        answered,
        [added(Err(AddRepositoryError::TakenBack {
            repository: Box::new(repository(DOCS)),
            error: not_made(),
        }))]
    );
    assert_eq!(machine.kept(), on_the_platform());
    assert_eq!(machine.can_join(), ["docs", "widgets"]);
}

#[test]
fn a_worktree_that_is_half_made_stays_with_the_reason_and_the_next_try_goes_on_with_it() {
    let mut machine = making_the_docs();
    let path = PathBuf::from("/git/kp/fix-links/docs");
    let error = RemoveWorktreeError::NotRemoved {
        path: path.clone(),
        reason: "it is busy".into(),
    };
    let half_made = MakeWorktreeError::HalfMade {
        path,
        reason: "the disk is full".into(),
        error: Box::new(TakeBackError::Worktree { error }),
    };

    let answered = machine.made(Err(WorktreesNotMade {
        error: half_made,
        left: vec![],
    }));

    assert!(
        matches!(
            answered.as_slice(),
            [Output::Answer {
                answer: Answer::RepositoryAdded(Err(AddRepositoryError::NotMade { .. })),
                ..
            }]
        ),
        "{answered:?}"
    );
    assert_eq!(machine.kept(), while_the_docs_join());
    assert_eq!(machine.can_join(), ["docs"], "that one alone");
    assert_eq!(
        machine.refuses(WIDGETS),
        AddRepositoryError::Unfinished {
            workspace: at_links()
        }
    );

    machine.disk.push(found(
        "/git/kp/fix-links/docs",
        DOCS,
        "fix/links",
        WorktreeKind::HalfMade,
    ));
    machine.branches.push("fix/links");
    let reading = machine.add(ID, DOCS);
    let making = machine.taken(&reading);
    let answers = machine.goes_on(making.clone());

    let [Output::MakeWorktrees { worktrees, .. }] = making.as_slice() else {
        panic!("nothing is made: {making:?}");
    };
    assert_eq!(
        worktrees[0].at_path,
        AtPath::HalfMade {
            within: "/git/kp".into()
        }
    );
    assert!(
        matches!(
            answers.as_slice(),
            [(ID, Answer::RepositoryAdded(Ok(made)))] if made.parts().unfinished.is_none()
        ),
        "{answers:?}"
    );
}

#[test]
fn a_workspace_that_can_take_no_repository_refuses_it_and_offers_none() {
    let clone_itself = changed(on_the_platform(), |it| it.layout = Layout::IsWorktree);
    let archived = changed(on_the_platform(), |it| it.archived_at = Some(now()));
    let workspace = at_links;
    for (kept, expected) in [
        (
            clone_itself,
            AddRepositoryError::IsWorktree {
                workspace: workspace(),
            },
        ),
        (
            archived,
            AddRepositoryError::Ended {
                workspace: workspace(),
            },
        ),
        (
            changed(on_the_platform(), |it| {
                it.unfinished = Some(Unfinished::Making)
            }),
            AddRepositoryError::Unfinished {
                workspace: workspace(),
            },
        ),
    ] {
        let mut machine = Machine::with(kept);
        assert_eq!(machine.can_join(), Vec::<String>::new());
        assert_eq!(machine.refuses(DOCS), expected);
    }
}

#[test]
fn a_repository_whose_worktree_would_have_the_directory_of_another_is_refused_and_not_offered() {
    let mut machine = Machine::with(on_the_platform());
    let fork = "github.com/tom/platform";
    let clone = found("/git/kp/fork", fork, "main", WorktreeKind::Clone);
    machine.disk.push(clone);
    machine.search();

    assert_eq!(machine.can_join(), ["docs", "widgets"]);
    let name = "platform".to_owned();
    assert_eq!(
        machine.refuses(fork),
        AddRepositoryError::Refused {
            error: Box::new(StartWorkspaceError::SameDirectory { name }),
        }
    );
}

#[test]
fn a_repository_that_the_workspace_has_or_that_is_not_of_its_project_is_refused() {
    let mut machine = Machine::with(on_the_platform());

    let has_it = machine.refuses(PLATFORM);

    assert_eq!(
        has_it,
        AddRepositoryError::HasRepository {
            workspace: at_links(),
            repository: Box::new(repository(PLATFORM)),
        }
    );
    // The second would have the directory of the platform too.
    for other in ["github.com/tom/notes", "github.com/tom/platform"] {
        let not_of_project = StartWorkspaceError::NotOfProject {
            repository: repository(other),
            project: kp(),
        };
        assert_eq!(machine.refuses(other), refused(not_of_project));
    }
}

#[test]
fn a_stacked_workspace_starts_the_new_branch_from_the_top_of_its_parent() {
    let of_both = links(vec![touched(PLATFORM, None), touched(DOCS, None)]);
    let parent = changed(of_both, |it| {
        it.address = "kp/users".parse().expect("an address");
        it.directory = WorkspaceDir::new(Path::new("users")).expect("a directory");
        for touched in &mut it.repositories {
            touched.branches = vec![branch("feat/users")];
        }
    });
    let child = links(vec![touched(PLATFORM, Some("feat/users"))]);
    let child = changed(child, |it| it.parent = Some(parent.parts().address.clone()));
    let mut machine = Machine::with_all(vec![child, parent]);
    machine.branches = vec!["main", "feat/users"];

    let reading = machine.add(ID, DOCS);
    machine.taken(&reading);
    let making = machine.saved();

    let users = BranchStart::Branch {
        base: branch("feat/users"),
    };
    let [Output::MakeWorktrees { worktrees, .. }] = making.as_slice() else {
        panic!("nothing is made: {making:?}");
    };
    assert_eq!(worktrees, &[docs_from(users)]);
}
