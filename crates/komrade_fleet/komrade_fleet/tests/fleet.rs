//! The fleet as a state machine, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use komrade_fleet::{
    Answer, ChangeProjectError, DeclareProjectError, DirectoryStoreError, Factory, Fleet,
    FleetDirectory, FleetEvent, FoundClone, Input, LoadedDirectory, NamedRepositories, Output,
    Project, ProjectChange, ProjectDir, ProjectDirsError, ProjectWorkspacesError, ReadBack,
    RemoveFactoryError, RemoveProjectError, Request, RequestId,
};
use komrade_kernel::{
    FactoryName, KomradeName, MachineName, ProjectName, Repository, WorkspaceAddress,
};

fn name(text: &str) -> ProjectName {
    ProjectName::new(text).expect("a project name")
}

fn tom() -> KomradeName {
    KomradeName::new("tom").expect("a name")
}

fn acme() -> FactoryName {
    FactoryName::new("acme").expect("a factory name")
}

/// The directory of `laptop` with the factory `acme`, and no project.
fn directory_with_acme() -> FleetDirectory {
    let mut directory = FleetDirectory::new(laptop());
    directory
        .declare_factory(Factory::new(acme(), BTreeSet::new(), laptop()).expect("a factory"))
        .expect("declared");
    directory
}

/// The fleet of `laptop` with the factory `acme`, and no project.
fn fleet_with_acme() -> Fleet {
    Fleet::kept(whole(directory_with_acme()), tom(), root()).0
}

fn laptop() -> MachineName {
    MachineName::new("laptop").expect("a machine name")
}

fn repository(text: &str) -> Repository {
    text.parse().expect("a repository")
}

fn project(called: &str, aliases: &[&str], repositories: &[&str]) -> Project {
    Project::new(
        name(called),
        aliases.iter().copied().map(name).collect(),
        repositories.iter().copied().map(repository).collect(),
        acme(),
    )
    .expect("a project")
}

fn asked(id: u64, request: Request) -> Input {
    Input::Asked {
        id: RequestId::new(id),
        request,
    }
}

fn dir(text: &str) -> ProjectDir {
    ProjectDir::new(text).expect("a directory")
}

fn root() -> ProjectDir {
    dir("/srv/projects")
}

fn clone(path: &str, of: &str) -> FoundClone {
    FoundClone {
        path: PathBuf::from(path),
        repository: repository(of),
    }
}

/// The request to declare `called`, on no repository, in `directory` when there is one.
fn declare(called: &str, directory: Option<&str>) -> Request {
    Request::DeclareProject {
        name: name(called),
        factory: None,
        aliases: BTreeSet::new(),
        repositories: NamedRepositories::default(),
        default_repositories: NamedRepositories::default(),
        codes: BTreeMap::new(),
        directory: directory.map(dir),
    }
}

/// What the edge answers to a request `id` whose directory it made and whose change it kept.
fn made_and_kept(fleet: &mut Fleet, id: u64, directory: &str) -> Vec<Output> {
    let id = RequestId::new(id);
    let saving = fleet.handle(Input::DirectoryMade {
        id,
        made: Ok(dir(directory)),
    });
    assert!(
        matches!(saving.as_slice(), [Output::Save { .. }]),
        "{saving:?}"
    );
    fleet.handle(Input::Saved { id, saved: Ok(()) })
}

/// The fleet of `laptop` with the projects `cruxy`, at `/git/cruxy`, and `komrade`, below it.
fn fleet() -> Fleet {
    let mut directory = directory_with_acme();
    directory
        .declare(project("cruxy", &[], &[]), Some(dir("/git/cruxy")))
        .expect("declared");
    directory
        .declare(
            project("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]),
            Some(dir("/git/cruxy/komrade")),
        )
        .expect("declared");
    Fleet::kept(whole(directory), tom(), root()).0
}

fn repositories_of(fleet: &Fleet, called: &str) -> Vec<String> {
    let project = fleet.directory().project(&name(called)).expect("a project");
    fleet
        .repositories_of(project)
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn the_first_start_makes_the_directory_of_this_machine_with_no_factory() {
    let (fleet, outputs) = Fleet::founded(laptop(), tom(), root());

    let directory = FleetDirectory::new(laptop()).with_me(tom());
    assert_eq!(fleet.directory(), &directory);
    assert_eq!(
        outputs,
        [Output::Save {
            id: None,
            directory
        }]
    );
}

fn whole(directory: FleetDirectory) -> LoadedDirectory {
    LoadedDirectory {
        directory,
        read: ReadBack::Whole,
    }
}

#[test]
fn a_directory_that_was_read_in_part_has_my_name_and_is_not_saved_at_the_start() {
    let loaded = LoadedDirectory {
        directory: directory_with_acme(),
        read: ReadBack::InPart,
    };

    let (fleet, outputs) = Fleet::kept(loaded, tom(), root());

    assert_eq!(fleet.directory().me(), Some(&tom()));
    assert_eq!(outputs, []);
}

#[test]
fn a_directory_that_was_kept_without_my_name_gets_it_and_keeps_it() {
    let kept = directory_with_acme();
    let (fleet, outputs) = Fleet::kept(whole(kept.clone()), tom(), root());

    let directory = kept.with_me(tom());
    assert_eq!(fleet.directory(), &directory);
    assert_eq!(
        outputs,
        [Output::Save {
            id: None,
            directory: directory.clone()
        }]
    );

    let another = KomradeName::new("thomas").expect("a name");
    let (fleet, outputs) = Fleet::kept(whole(directory), another, root());
    assert_eq!(fleet.directory().me(), Some(&tom()));
    assert_eq!(outputs, []);
}

#[test]
fn a_factory_is_declared_and_goes_again_without_a_directory_of_its_own() {
    let (mut fleet, _) = Fleet::founded(laptop(), tom(), root());
    let factory = Factory::new(acme(), BTreeSet::new(), laptop()).expect("a factory");
    let mut kept = |id: u64, request: Request| {
        let saving = fleet.handle(asked(id, request));
        assert!(
            matches!(saving.as_slice(), [Output::Save { .. }]),
            "{saving:?}"
        );
        let id = RequestId::new(id);
        let answered = fleet.handle(Input::Saved { id, saved: Ok(()) });
        (answered, fleet.directory().clone())
    };

    let (declared, with_it) = kept(
        1,
        Request::DeclareFactory {
            name: acme(),
            aliases: BTreeSet::new(),
            hub: None,
        },
    );
    let (removed, without) = kept(2, Request::RemoveFactory { factory: acme() });

    assert_eq!(with_it, directory_with_acme().with_me(tom()));
    assert_eq!(
        declared,
        [
            Output::Emit(FleetEvent::FactoryDeclared {
                factory: factory.clone()
            }),
            Output::Emit(FleetEvent::DirectoryStated { directory: with_it }),
            Output::Answer {
                id: RequestId::new(1),
                answer: Answer::FactoryDeclared(Ok(factory.clone()))
            },
        ]
    );
    assert_eq!(
        removed,
        [
            Output::Emit(FleetEvent::FactoryRemoved { name: acme() }),
            Output::Emit(FleetEvent::DirectoryStated { directory: without }),
            Output::Answer {
                id: RequestId::new(2),
                answer: Answer::FactoryRemoved(Ok(factory))
            },
        ]
    );
}

#[test]
fn a_factory_with_a_project_stays_and_a_project_needs_a_factory() {
    let id = RequestId::new(1);
    let refused = fleet().handle(asked(1, Request::RemoveFactory { factory: acme() }));
    let (mut empty, _) = Fleet::founded(laptop(), tom(), root());
    let homeless = empty.handle(asked(1, declare("gmq", Some("/git/gmq"))));

    assert_eq!(
        refused,
        [Output::Answer {
            id,
            answer: Answer::FactoryRemoved(Err(RemoveFactoryError::HasProjects {
                factory: acme(),
                projects: BTreeSet::from([name("cruxy"), name("komrade")]),
            }))
        }]
    );
    assert_eq!(
        homeless,
        [Output::Answer {
            id,
            answer: Answer::ProjectDeclared(Err(DeclareProjectError::NoFactory))
        }],
        "no directory is made for it"
    );
}

#[test]
fn a_project_is_declared_once_its_directory_is_made_and_the_change_is_kept() {
    let mut fleet = fleet_with_acme();
    let id = RequestId::new(1);

    let asked_for = fleet.handle(asked(1, declare("gmq", Some("/tmp/gmq"))));
    let saving = fleet.handle(Input::DirectoryMade {
        id,
        made: Ok(dir("/private/tmp/gmq")),
    });
    let before = fleet.directory().clone();
    let kept = fleet.handle(Input::Saved { id, saved: Ok(()) });

    let gmq = project("gmq", &[], &[]);
    assert_eq!(
        asked_for,
        [Output::MakeDirectory {
            id,
            directory: dir("/tmp/gmq")
        }]
    );
    assert_eq!(before.projects().count(), 0);
    assert_eq!(
        saving,
        [Output::Save {
            id: Some(id),
            directory: fleet.directory().clone()
        }]
    );
    assert_eq!(
        kept,
        [
            Output::Emit(FleetEvent::ProjectDeclared {
                project: gmq.clone()
            }),
            Output::Emit(FleetEvent::DirectoryStated {
                directory: fleet.directory().clone()
            }),
            Output::Answer {
                id,
                answer: Answer::ProjectDeclared(Ok(gmq))
            },
            Output::Search {
                directory: dir("/private/tmp/gmq")
            },
        ]
    );
    assert_eq!(
        fleet.directory().directory_of(&name("gmq")),
        Some(&dir("/private/tmp/gmq"))
    );
}

#[test]
fn a_project_with_no_directory_gets_one_of_its_name_below_the_root() {
    let mut fleet = fleet_with_acme();

    let asked_for = fleet.handle(asked(1, declare("gmq", None)));

    assert_eq!(
        asked_for,
        [Output::MakeDirectory {
            id: RequestId::new(1),
            directory: dir("/srv/projects/gmq")
        }]
    );
}

#[test]
fn a_change_that_is_not_kept_is_refused_and_changes_nothing() {
    let mut fleet = fleet();
    let before = fleet.clone();
    let lost = DirectoryStoreError {
        reason: "the disk is full".into(),
    };
    let id = RequestId::new(1);

    fleet.handle(asked(
        1,
        Request::RemoveProject {
            project: name("kp"),
        },
    ));
    fleet.handle(Input::WorkspacesTold {
        id,
        left: Ok(BTreeSet::new()),
    });
    let answered = fleet.handle(Input::Saved {
        id,
        saved: Err(lost.clone()),
    });

    assert_eq!(
        answered,
        [Output::Answer {
            id,
            answer: Answer::ProjectRemoved(Err(RemoveProjectError::NotKept { error: lost }))
        }]
    );
    assert_eq!(fleet, before);
}

#[test]
fn a_refused_request_makes_no_directory_and_saves_nothing() {
    let mut fleet = fleet();

    let taken = fleet.handle(asked(1, declare("beta", Some("/git/cruxy"))));
    let unknown = fleet.handle(asked(
        2,
        Request::ChangeProject {
            project: name("gmq"),
            change: ProjectChange::default(),
        },
    ));

    assert_eq!(
        taken,
        [Output::Answer {
            id: RequestId::new(1),
            answer: Answer::ProjectDeclared(Err(DeclareProjectError::DirectoryTaken {
                directory: dir("/git/cruxy"),
                project: name("cruxy"),
            }))
        }]
    );
    assert_eq!(
        unknown,
        [Output::Answer {
            id: RequestId::new(2),
            answer: Answer::ProjectChanged(Err(ChangeProjectError::UnknownProject {
                name: name("gmq")
            }))
        }]
    );
}

#[test]
fn a_directory_that_cannot_be_made_or_reaches_another_project_s_is_refused() {
    let mut fleet = fleet();
    let before = fleet.clone();

    fleet.handle(asked(1, declare("beta", Some("/etc/hosts"))));
    let not_made = fleet.handle(Input::DirectoryMade {
        id: RequestId::new(1),
        made: Err(ProjectDirsError {
            reason: "it is a file".into(),
        }),
    });
    fleet.handle(asked(2, declare("beta", Some("/link/to/cruxy"))));
    let linked = fleet.handle(Input::DirectoryMade {
        id: RequestId::new(2),
        made: Ok(dir("/git/cruxy")),
    });

    assert_eq!(
        not_made,
        [Output::Answer {
            id: RequestId::new(1),
            answer: Answer::ProjectDeclared(Err(DeclareProjectError::DirectoryUnusable {
                directory: dir("/etc/hosts"),
                reason: "it is a file".into(),
            }))
        }]
    );
    assert_eq!(
        linked,
        [Output::Answer {
            id: RequestId::new(2),
            answer: Answer::ProjectDeclared(Err(DeclareProjectError::DirectoryTaken {
                directory: dir("/git/cruxy"),
                project: name("cruxy"),
            }))
        }]
    );
    assert_eq!(fleet, before);
}

#[test]
fn a_request_waits_until_the_one_before_it_is_answered() {
    let mut fleet = fleet_with_acme();

    fleet.handle(asked(1, declare("gmq", Some("/git/gmq"))));
    let waits = fleet.handle(asked(
        2,
        Request::RemoveProject {
            project: name("gmq"),
        },
    ));
    let then = made_and_kept(&mut fleet, 1, "/git/gmq");

    assert_eq!(waits, []);
    assert!(
        matches!(
            then.as_slice(),
            [
                Output::Emit(FleetEvent::ProjectDeclared { .. }),
                Output::Emit(FleetEvent::DirectoryStated { .. }),
                Output::Answer { .. },
                Output::Search { .. },
                Output::AskWorkspaces { id, .. },
            ] if *id == RequestId::new(2)
        ),
        "{then:?}"
    );
}

#[test]
fn the_repositories_of_a_project_are_the_named_ones_and_those_of_the_clones_it_holds() {
    let mut fleet = fleet();

    fleet.handle(Input::Searched {
        directory: dir("/git/cruxy"),
        clones: BTreeSet::from([
            clone("/git/cruxy/website", "github.com/cruxy-eu/website"),
            clone("/git/cruxy/komrade/docs", "github.com/cruxy-eu/docs"),
        ]),
    });

    assert_eq!(
        repositories_of(&fleet, "cruxy"),
        ["github.com/cruxy-eu/website"]
    );
    assert_eq!(
        repositories_of(&fleet, "komrade"),
        ["github.com/cruxy-eu/docs", "github.com/cruxy-eu/komrade"]
    );
}

#[test]
fn a_directory_that_changes_is_searched_and_what_was_found_in_the_old_one_is_gone() {
    let mut fleet = fleet();
    let website = clone("/git/cruxy/website", "github.com/cruxy-eu/website");
    fleet.handle(Input::Searched {
        directory: dir("/git/cruxy"),
        clones: BTreeSet::from([website.clone()]),
    });

    fleet.handle(asked(
        1,
        Request::ChangeProject {
            project: name("cruxy"),
            change: ProjectChange {
                directory: Some(dir("/work")),
                ..ProjectChange::default()
            },
        },
    ));
    let changed = made_and_kept(&mut fleet, 1, "/work");
    // The search of the old directory was still under way.
    fleet.handle(Input::Searched {
        directory: dir("/git/cruxy"),
        clones: BTreeSet::from([website]),
    });

    assert_eq!(
        changed.last(),
        Some(&Output::Search {
            directory: dir("/work")
        })
    );
    assert_eq!(repositories_of(&fleet, "cruxy"), Vec::<String>::new());
}

#[test]
fn a_default_set_is_kept_until_it_is_changed_and_is_of_the_project() {
    let set = |texts: &[&str]| texts.iter().copied().map(repository).collect();
    let change = |default_repositories| Request::ChangeProject {
        project: name("kp"),
        change: ProjectChange {
            repositories: Some(set(&["github.com/cruxy-eu/website"])),
            default_repositories,
            ..ProjectChange::default()
        },
    };
    let default_set = |fleet: &Fleet| {
        let project = fleet.directory().project(&name("kp")).expect("a project");
        project.default_repositories().clone()
    };
    let docs = "github.com/cruxy-eu/docs";
    let mut fleet = fleet();
    let mut changed = |id, default_repositories| {
        fleet.handle(asked(id, change(default_repositories)));
        let id = RequestId::new(id);
        fleet.handle(Input::Saved { id, saved: Ok(()) });
        (default_set(&fleet), repositories_of(&fleet, "komrade"))
    };

    let given = changed(1, Some(set(&[docs])));
    let left_alone = changed(2, None);
    let taken_away = changed(3, Some(NamedRepositories::default()));

    let both = vec![docs.to_owned(), "github.com/cruxy-eu/website".to_owned()];
    assert_eq!(given, (set(&[docs]), both.clone()));
    assert_eq!(left_alone, (set(&[docs]), both));
    assert_eq!(
        taken_away,
        (
            NamedRepositories::default(),
            vec!["github.com/cruxy-eu/website".to_owned()]
        )
    );
}

#[test]
fn a_project_goes_once_no_workspace_is_left_in_it() {
    let id = RequestId::new(1);
    let remove = || {
        asked(
            1,
            Request::RemoveProject {
                project: name("kp"),
            },
        )
    };
    let inbox: WorkspaceAddress = "komrade/fix-inbox".parse().expect("an address");
    let authz: WorkspaceAddress = "komrade/0.19/authz".parse().expect("an address");
    let unread = ProjectWorkspacesError {
        reason: "the disk is broken".into(),
    };
    let refused_with = |left| {
        let mut fleet = fleet();
        let before = fleet.clone();
        let asking = fleet.handle(remove());
        let answered = fleet.handle(Input::WorkspacesTold { id, left });
        assert_eq!(
            asking,
            [Output::AskWorkspaces {
                id,
                project: name("komrade")
            }]
        );
        assert_eq!(fleet, before);
        match answered.as_slice() {
            [
                Output::Answer {
                    answer: Answer::ProjectRemoved(Err(error)),
                    ..
                },
            ] => error.clone(),
            other => panic!("not refused: {other:?}"),
        }
    };

    let with_two = refused_with(Ok([inbox.clone(), authz.clone()].into()));
    let not_known = refused_with(Err(unread.clone()));
    let mut empty = fleet();
    empty.handle(remove());
    let saving = empty.handle(Input::WorkspacesTold {
        id,
        left: Ok(BTreeSet::new()),
    });

    assert_eq!(
        with_two,
        RemoveProjectError::HasWorkspaces {
            project: name("komrade"),
            workspaces: [inbox, authz].into(),
        }
    );
    let said = with_two.to_string();
    for named in [
        "`komrade/fix-inbox`",
        "`komrade/0.19/authz`",
        "`komrade workspace archive`",
        "`komrade workspace rm`",
    ] {
        assert!(said.contains(named), "{said}");
    }
    assert_eq!(
        not_known,
        RemoveProjectError::WorkspacesNotKnown {
            project: name("komrade"),
            error: unread,
        }
    );
    assert!(
        matches!(saving.as_slice(), [Output::Save { id: Some(_), directory }]
            if directory.project(&name("komrade")).is_none()),
        "{saving:?}"
    );
}

#[test]
fn a_repository_that_is_not_named_any_more_stays_the_project_s_while_a_worktree_of_it_is_there() {
    let mut fleet = fleet();
    fleet.handle(Input::Searched {
        directory: dir("/git/cruxy/komrade"),
        clones: BTreeSet::from([clone(
            "/git/cruxy/komrade/fix-inbox",
            "github.com/cruxy-eu/komrade",
        )]),
    });

    fleet.handle(asked(
        1,
        Request::ChangeProject {
            project: name("kp"),
            change: ProjectChange {
                repositories: Some(NamedRepositories::default()),
                ..ProjectChange::default()
            },
        },
    ));
    let id = RequestId::new(1);
    fleet.handle(Input::Saved { id, saved: Ok(()) });

    let project = fleet.directory().project(&name("kp")).expect("a project");
    assert_eq!(project.repositories(), &NamedRepositories::default());
    assert_eq!(
        repositories_of(&fleet, "komrade"),
        ["github.com/cruxy-eu/komrade"]
    );
}
