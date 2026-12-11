//! The fleet as a state machine, driven by plain function calls.

use std::collections::BTreeSet;
use std::path::PathBuf;

use komrade_fleet::{
    Answer, ChangeFactoryError, Factory, FactoryChange, Fleet, FleetDirectory, FleetEvent,
    FoundClone, Input, LeftOut, Output, ProjectFound, RemoveFactoryError, Request, RequestId,
};
use komrade_kernel::{FactoryName, MachineName, Repository};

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

#[test]
fn the_first_start_makes_the_directory_of_this_machine_with_a_factory_of_each_project() {
    let projects = [
        ProjectFound {
            name: "komrade".into(),
            aliases: vec!["kp".into()],
            repository: None,
            clones: vec![FoundClone {
                path: PathBuf::from("/git/cruxy/komrade/main"),
                repository: repository("github.com/cruxy-eu/komrade"),
            }],
        },
        ProjectFound {
            name: "scratch".into(),
            aliases: vec![],
            repository: None,
            clones: vec![],
        },
    ];

    let (fleet, outputs) = Fleet::founded(laptop(), &projects);

    let komrade = factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
    let mut directory = FleetDirectory::new(laptop());
    directory.declare(komrade.clone()).expect("declared");
    assert_eq!(fleet.directory(), &directory);
    assert_eq!(
        outputs,
        [
            Output::Save { directory },
            Output::LeftOut(LeftOut::NoRepository {
                project: "scratch".into()
            }),
            Output::Emit(FleetEvent::FactoryDeclared { factory: komrade }),
        ]
    );
}

#[test]
fn a_change_is_saved_said_and_answered_and_a_refusal_only_answered() {
    let mut directory = FleetDirectory::new(laptop());
    directory
        .declare(factory(
            "komrade",
            &["kp"],
            &["github.com/cruxy-eu/komrade"],
        ))
        .expect("declared");
    let mut fleet = Fleet::kept(directory);

    let changed = fleet.handle(asked(
        1,
        Request::ChangeFactory {
            factory: name("kp"),
            change: FactoryChange {
                aliases: None,
                repositories: Some(BTreeSet::from([
                    repository("github.com/cruxy-eu/komrade"),
                    repository("github.com/cruxy-eu/komrade-docs"),
                ])),
            },
        },
    ));
    let refused = fleet.handle(asked(
        2,
        Request::RemoveFactory {
            factory: name("gmq"),
        },
    ));

    let now = factory(
        "komrade",
        &["kp"],
        &[
            "github.com/cruxy-eu/komrade",
            "github.com/cruxy-eu/komrade-docs",
        ],
    );
    assert_eq!(
        changed,
        [
            Output::Save {
                directory: fleet.directory().clone()
            },
            Output::Emit(FleetEvent::FactoryChanged {
                factory: now.clone()
            }),
            Output::Answer {
                id: RequestId::new(1),
                answer: Answer::FactoryChanged(Ok(now)),
            },
        ]
    );
    assert_eq!(
        refused,
        [Output::Answer {
            id: RequestId::new(2),
            answer: Answer::FactoryRemoved(Err(RemoveFactoryError::UnknownFactory {
                name: name("gmq")
            })),
        }]
    );
}

#[test]
fn a_declared_factory_has_this_machine_as_its_hub_and_is_removed_by_an_alias() {
    let (mut fleet, _) = Fleet::founded(laptop(), &[]);

    let declared = fleet.handle(asked(
        1,
        Request::DeclareFactory {
            name: name("gmq"),
            aliases: BTreeSet::from([name("gaslightmq")]),
            repositories: BTreeSet::from([repository("github.com/cruxy/gaslightmq")]),
            hub: None,
        },
    ));
    let removed = fleet.handle(asked(
        2,
        Request::RemoveFactory {
            factory: name("gaslightmq"),
        },
    ));
    let gone = fleet.handle(asked(
        3,
        Request::ChangeFactory {
            factory: name("gmq"),
            change: FactoryChange::default(),
        },
    ));

    let gmq = factory("gmq", &["gaslightmq"], &["github.com/cruxy/gaslightmq"]);
    assert_eq!(
        declared.last(),
        Some(&Output::Answer {
            id: RequestId::new(1),
            answer: Answer::FactoryDeclared(Ok(gmq.clone())),
        })
    );
    assert_eq!(
        removed[1],
        Output::Emit(FleetEvent::FactoryRemoved { name: name("gmq") })
    );
    assert_eq!(fleet.directory().factories().count(), 0);
    assert_eq!(
        gone,
        [Output::Answer {
            id: RequestId::new(3),
            answer: Answer::FactoryChanged(Err(ChangeFactoryError::UnknownFactory {
                name: name("gmq")
            })),
        }]
    );
}
