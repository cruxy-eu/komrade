//! The fleet as a state machine, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use komrade_fleet::{
    Answer, ChangeFactoryError, DeclareFactoryError, DirectoryStoreError, Factory, FactoryChange,
    FactoryDir, FactoryDirsError, FactoryWorkspacesError, Fleet, FleetDirectory, FleetEvent,
    FoundClone, Input, NamedRepositories, Output, RemoveFactoryError, Request, RequestId,
};
use komrade_kernel::{FactoryName, MachineName, Repository, WorkspaceAddress};

fn name(text: &str) -> FactoryName {
    FactoryName::new(text).expect("a factory name")
}

fn laptop() -> MachineName {
    MachineName::new("laptop").expect("a machine name")
}

fn repository(text: &str) -> Repository {
    text.parse().expect("a repository")
}

fn factory(called: &str, aliases: &[&str], repositories: &[&str]) -> Factory {
    Factory::new(
        name(called),
        aliases.iter().copied().map(name).collect(),
        repositories.iter().copied().map(repository).collect(),
        laptop(),
    )
    .expect("a factory")
}

fn asked(id: u64, request: Request) -> Input {
    Input::Asked {
        id: RequestId::new(id),
        request,
    }
}

fn dir(text: &str) -> FactoryDir {
    FactoryDir::new(text).expect("a directory")
}

fn root() -> FactoryDir {
    dir("/srv/factories")
}

fn clone(path: &str, of: &str) -> FoundClone {
    FoundClone {
        path: PathBuf::from(path),
        repository: repository(of),
    }
}

/// The request to declare `called`, on no repository, in `directory` when there is one.
fn declare(called: &str, directory: Option<&str>) -> Request {
    Request::DeclareFactory {
        name: name(called),
        aliases: BTreeSet::new(),
        repositories: NamedRepositories::default(),
        default_repositories: NamedRepositories::default(),
        codes: BTreeMap::new(),
        hub: None,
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

/// The fleet of `laptop` with the factories `cruxy`, at `/git/cruxy`, and `komrade`, below it.
fn fleet() -> Fleet {
    let mut directory = FleetDirectory::new(laptop());
    directory
        .declare(factory("cruxy", &[], &[]), Some(dir("/git/cruxy")))
        .expect("declared");
    directory
        .declare(
            factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]),
            Some(dir("/git/cruxy/komrade")),
        )
        .expect("declared");
    Fleet::kept(directory, root()).0
}

fn repositories_of(fleet: &Fleet, called: &str) -> Vec<String> {
    let factory = fleet.directory().factory(&name(called)).expect("a factory");
    fleet
        .repositories_of(factory)
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn the_first_start_makes_the_directory_of_this_machine_with_no_factory() {
    let (fleet, outputs) = Fleet::founded(laptop(), root());

    let directory = FleetDirectory::new(laptop());
    assert_eq!(fleet.directory(), &directory);
    assert_eq!(
        outputs,
        [Output::Save {
            id: None,
            directory
        }]
    );
}

#[test]
fn a_factory_is_declared_once_its_directory_is_made_and_the_change_is_kept() {
    let (mut fleet, _) = Fleet::founded(laptop(), root());
    let id = RequestId::new(1);

    let asked_for = fleet.handle(asked(1, declare("gmq", Some("/tmp/gmq"))));
    let saving = fleet.handle(Input::DirectoryMade {
        id,
        made: Ok(dir("/private/tmp/gmq")),
    });
    let before = fleet.directory().clone();
    let kept = fleet.handle(Input::Saved { id, saved: Ok(()) });

    let gmq = factory("gmq", &[], &[]);
    assert_eq!(
        asked_for,
        [Output::MakeDirectory {
            id,
            directory: dir("/tmp/gmq")
        }]
    );
    assert_eq!(before.factories().count(), 0);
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
            Output::Emit(FleetEvent::FactoryDeclared {
                factory: gmq.clone()
            }),
            Output::Emit(FleetEvent::DirectoryStated {
                directory: fleet.directory().clone()
            }),
            Output::Answer {
                id,
                answer: Answer::FactoryDeclared(Ok(gmq))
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
fn a_factory_with_no_directory_gets_one_of_its_name_below_the_root() {
    let (mut fleet, _) = Fleet::founded(laptop(), root());

    let asked_for = fleet.handle(asked(1, declare("gmq", None)));

    assert_eq!(
        asked_for,
        [Output::MakeDirectory {
            id: RequestId::new(1),
            directory: dir("/srv/factories/gmq")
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
        Request::RemoveFactory {
            factory: name("kp"),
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
            answer: Answer::FactoryRemoved(Err(RemoveFactoryError::NotKept { error: lost }))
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
        Request::ChangeFactory {
            factory: name("gmq"),
            change: FactoryChange::default(),
        },
    ));

    assert_eq!(
        taken,
        [Output::Answer {
            id: RequestId::new(1),
            answer: Answer::FactoryDeclared(Err(DeclareFactoryError::DirectoryTaken {
                directory: dir("/git/cruxy"),
                factory: name("cruxy"),
            }))
        }]
    );
    assert_eq!(
        unknown,
        [Output::Answer {
            id: RequestId::new(2),
            answer: Answer::FactoryChanged(Err(ChangeFactoryError::UnknownFactory {
                name: name("gmq")
            }))
        }]
    );
}

#[test]
fn a_directory_that_cannot_be_made_or_reaches_another_factory_s_is_refused() {
    let mut fleet = fleet();
    let before = fleet.clone();

    fleet.handle(asked(1, declare("beta", Some("/etc/hosts"))));
    let not_made = fleet.handle(Input::DirectoryMade {
        id: RequestId::new(1),
        made: Err(FactoryDirsError {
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
            answer: Answer::FactoryDeclared(Err(DeclareFactoryError::DirectoryUnusable {
                directory: dir("/etc/hosts"),
                reason: "it is a file".into(),
            }))
        }]
    );
    assert_eq!(
        linked,
        [Output::Answer {
            id: RequestId::new(2),
            answer: Answer::FactoryDeclared(Err(DeclareFactoryError::DirectoryTaken {
                directory: dir("/git/cruxy"),
                factory: name("cruxy"),
            }))
        }]
    );
    assert_eq!(fleet, before);
}

#[test]
fn a_request_waits_until_the_one_before_it_is_answered() {
    let (mut fleet, _) = Fleet::founded(laptop(), root());

    fleet.handle(asked(1, declare("gmq", Some("/git/gmq"))));
    let waits = fleet.handle(asked(
        2,
        Request::RemoveFactory {
            factory: name("gmq"),
        },
    ));
    let then = made_and_kept(&mut fleet, 1, "/git/gmq");

    assert_eq!(waits, []);
    assert!(
        matches!(
            then.as_slice(),
            [
                Output::Emit(FleetEvent::FactoryDeclared { .. }),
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
fn the_repositories_of_a_factory_are_the_named_ones_and_those_of_the_clones_it_holds() {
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
        Request::ChangeFactory {
            factory: name("cruxy"),
            change: FactoryChange {
                directory: Some(dir("/work")),
                ..FactoryChange::default()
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
fn a_default_set_is_kept_until_it_is_changed_and_is_of_the_factory() {
    let set = |texts: &[&str]| texts.iter().copied().map(repository).collect();
    let change = |default_repositories| Request::ChangeFactory {
        factory: name("kp"),
        change: FactoryChange {
            repositories: Some(set(&["github.com/cruxy-eu/website"])),
            default_repositories,
            ..FactoryChange::default()
        },
    };
    let default_set = |fleet: &Fleet| {
        let factory = fleet.directory().factory(&name("kp")).expect("a factory");
        factory.default_repositories().clone()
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
fn a_factory_goes_once_no_workspace_is_left_in_it() {
    let id = RequestId::new(1);
    let remove = || {
        asked(
            1,
            Request::RemoveFactory {
                factory: name("kp"),
            },
        )
    };
    let inbox: WorkspaceAddress = "komrade/fix-inbox".parse().expect("an address");
    let authz: WorkspaceAddress = "komrade/0.19/authz".parse().expect("an address");
    let unread = FactoryWorkspacesError {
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
                factory: name("komrade")
            }]
        );
        assert_eq!(fleet, before);
        match answered.as_slice() {
            [
                Output::Answer {
                    answer: Answer::FactoryRemoved(Err(error)),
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
        RemoveFactoryError::HasWorkspaces {
            factory: name("komrade"),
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
        RemoveFactoryError::WorkspacesNotKnown {
            factory: name("komrade"),
            error: unread,
        }
    );
    assert!(
        matches!(saving.as_slice(), [Output::Save { id: Some(_), directory }]
            if directory.factory(&name("komrade")).is_none()),
        "{saving:?}"
    );
}

#[test]
fn a_repository_that_is_not_named_any_more_stays_the_factory_s_while_a_worktree_of_it_is_there() {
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
        Request::ChangeFactory {
            factory: name("kp"),
            change: FactoryChange {
                repositories: Some(NamedRepositories::default()),
                ..FactoryChange::default()
            },
        },
    ));
    let id = RequestId::new(1);
    fleet.handle(Input::Saved { id, saved: Ok(()) });

    let factory = fleet.directory().factory(&name("kp")).expect("a factory");
    assert_eq!(factory.repositories(), &NamedRepositories::default());
    assert_eq!(
        repositories_of(&fleet, "komrade"),
        ["github.com/cruxy-eu/komrade"]
    );
}
