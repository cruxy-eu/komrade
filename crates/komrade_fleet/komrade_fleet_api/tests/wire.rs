//! The JSON of the fleet on the control plane, fixed.

use std::collections::BTreeMap;

use komrade_control_api::{AnyOperation, Operation, OperationRequest};
use komrade_fleet_api::{
    Activity, AddMachine, AddMachineError, ChangeFactory, ChangeFactoryError, ChangePolling,
    DeclareFactory, DeclareFactoryError, Directory, DirectoryChange, Factory, FleetOperation,
    Health, Invitation, ListMachines, ListedMachine, Machine, Mesh, OffMesh, PairMachine,
    PairMachineError, PairedMachine, PairingTicket, PollingChange, Reach, RemoveFactory,
    RemoveFactoryError, RemoveMachine, RemoveMachineError,
};
use komrade_kernel::{FactoryName, MachineName, Repository, RepositoryCode};
use serde_json::json;

fn name(text: &str) -> FactoryName {
    FactoryName::new(text).expect("a factory name")
}

fn laptop() -> MachineName {
    MachineName::new("laptop").expect("a machine name")
}

fn komrade() -> Repository {
    "github.com/cruxy-eu/komrade".parse().expect("a repository")
}

fn code(text: &str) -> RepositoryCode {
    RepositoryCode::new(text).expect("a code")
}

fn factory(called: &str, aliases: &[&str], repository: &str) -> Factory {
    Factory {
        name: name(called),
        aliases: aliases.iter().copied().map(name).collect(),
        repositories: vec![repository.parse().expect("a repository")],
        default_repositories: vec![],
        codes: BTreeMap::new(),
        hub: laptop(),
        directory: None,
    }
}

fn devbox() -> PairedMachine {
    PairedMachine {
        name: MachineName::new("devbox").expect("a machine name"),
        id: "9a".into(),
        outbound: true,
        inbound: false,
    }
}

#[test]
fn the_directory_is_its_machines_and_its_factories() {
    let directory = Directory {
        this_machine: laptop(),
        machines: vec![Machine { name: laptop() }],
        factories: vec![Factory {
            default_repositories: vec!["github.com/cruxy-eu/komrade".parse().expect("one")],
            codes: BTreeMap::from([(komrade(), code("kr"))]),
            directory: Some("/git/cruxy/komrade".into()),
            ..factory("komrade", &["kp"], "github.com/cruxy-eu/komrade")
        }],
        mesh: Mesh::Joined {
            id: "3f".into(),
            machines: vec![devbox()],
        },
    };

    let written = serde_json::to_value(&directory).expect("written");

    assert_eq!(
        written,
        json!({
            "this_machine": "laptop",
            "machines": [{ "name": "laptop" }],
            "factories": [{
                "name": "komrade",
                "aliases": ["kp"],
                "repositories": ["github.com/cruxy-eu/komrade"],
                "default_repositories": ["github.com/cruxy-eu/komrade"],
                "codes": { "github.com/cruxy-eu/komrade": "kr" },
                "hub": "laptop",
                "directory": "/git/cruxy/komrade",
            }],
            "mesh": {
                "state": "joined",
                "id": "3f",
                "machines": [
                    { "name": "devbox", "id": "9a", "outbound": true, "inbound": false },
                ],
            },
        })
    );
    assert_eq!(
        serde_json::from_value::<Directory>(written).expect("read"),
        directory
    );
}

#[test]
fn a_change_of_the_directory_says_which_factory_it_is_about() {
    let changed = DirectoryChange::FactoryChanged {
        factory: factory("gmq", &[], "github.com/cruxy/gaslightmq"),
    };
    let removed = DirectoryChange::FactoryRemoved { name: name("gmq") };

    assert_eq!(
        serde_json::to_value(&changed).expect("written"),
        json!({
            "change": "factory-changed",
            "factory": {
                "name": "gmq",
                "aliases": [],
                "repositories": ["github.com/cruxy/gaslightmq"],
                "hub": "laptop",
            },
        })
    );
    assert_eq!(
        serde_json::to_value(&removed).expect("written"),
        json!({ "change": "factory-removed", "name": "gmq" })
    );
}

#[test]
fn changes_keep_the_factories_by_name() {
    let mut directory = Directory {
        this_machine: laptop(),
        machines: vec![Machine { name: laptop() }],
        factories: vec![factory("komrade", &[], "github.com/cruxy-eu/komrade")],
        mesh: Mesh::Local,
    };

    directory.apply(DirectoryChange::FactoryChanged {
        factory: factory("gmq", &[], "github.com/cruxy/gaslightmq"),
    });
    directory.apply(DirectoryChange::FactoryChanged {
        factory: factory("komrade", &["kp"], "github.com/cruxy-eu/komrade"),
    });
    directory.apply(DirectoryChange::FactoryRemoved { name: name("gmq") });

    assert_eq!(
        directory.factories,
        [factory("komrade", &["kp"], "github.com/cruxy-eu/komrade")]
    );
    assert_eq!(
        directory.factory(&name("kp")).map(|factory| &factory.name),
        Some(&name("komrade"))
    );
}

#[test]
fn the_changes_to_a_later_directory_make_it() {
    let earlier = Directory {
        this_machine: laptop(),
        machines: vec![Machine { name: laptop() }],
        factories: vec![
            factory("gmq", &[], "github.com/cruxy/gaslightmq"),
            factory("komrade", &[], "github.com/cruxy-eu/komrade"),
            factory("robin", &[], "github.com/cruxy-eu/robin"),
        ],
        mesh: Mesh::Joining,
    };
    let later = Directory {
        factories: vec![
            factory("beta", &[], "github.com/cruxy-eu/beta"),
            factory("komrade", &["kp"], "github.com/cruxy-eu/komrade"),
            factory("robin", &[], "github.com/cruxy-eu/robin"),
        ],
        mesh: Mesh::Joined {
            id: "3f".into(),
            machines: vec![devbox()],
        },
        ..earlier.clone()
    };

    let changes = earlier.changes_to(&later);
    let mut changed = earlier.clone();
    for change in changes.clone() {
        changed.apply(change);
    }

    assert_eq!(changes.len(), 4);
    assert_eq!(changed, later);
    assert_eq!(later.changes_to(&later), []);
}

#[test]
fn the_operations_are_read_by_their_name() {
    let declared: FleetOperation = serde_json::from_value(json!({
        "operation": "declare-factory",
        "name": "komrade",
        "repositories": ["github.com/cruxy-eu/komrade", "git@github.com:cruxy-eu/docs.git"],
        "codes": { "github.com/cruxy-eu/komrade": "kr" },
        "directory": "/git/cruxy/komrade",
    }))
    .expect("read");
    let change = ChangeFactory {
        factory: name("kp"),
        aliases: Some(vec![]),
        repositories: None,
        default_repositories: None,
        codes: BTreeMap::new(),
        directory: None,
    };
    let coded = ChangeFactory {
        aliases: None,
        codes: BTreeMap::from([
            (komrade(), Some(code("kr"))),
            ("github.com/cruxy-eu/docs".parse().expect("one"), None),
        ]),
        ..change.clone()
    };
    let to_all = ChangeFactory {
        aliases: None,
        default_repositories: Some(vec![]),
        ..change.clone()
    };

    assert_eq!(
        declared,
        FleetOperation::DeclareFactory(DeclareFactory {
            name: name("komrade"),
            aliases: vec![],
            repositories: [
                "github.com/cruxy-eu/komrade",
                "git@github.com:cruxy-eu/docs.git"
            ]
            .map(|text| text.parse().expect("a repository"))
            .into(),
            default_repositories: vec![],
            codes: BTreeMap::from([(komrade(), code("kr"))]),
            hub: None,
            directory: Some("/git/cruxy/komrade".into()),
        })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&change)).expect("written"),
        json!({ "operation": "change-factory", "factory": "kp", "aliases": [] })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&to_all)).expect("written"),
        json!({ "operation": "change-factory", "factory": "kp", "default_repositories": [] })
    );
    let coded_json = json!({
        "operation": "change-factory",
        "factory": "kp",
        "codes": { "github.com/cruxy-eu/docs": null, "github.com/cruxy-eu/komrade": "kr" },
    });
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&coded)).expect("written"),
        coded_json
    );
    assert_eq!(
        serde_json::from_value::<FleetOperation>(coded_json).expect("read"),
        FleetOperation::ChangeFactory(coded)
    );
}

#[test]
fn the_errors_say_their_case() {
    assert_eq!(
        serde_json::to_value(ChangeFactoryError::NoCode {
            repository: komrade(),
        })
        .expect("written"),
        json!({ "error": "no-code", "repository": "github.com/cruxy-eu/komrade" })
    );
    assert_eq!(
        serde_json::to_value(ChangeFactoryError::CodeTaken {
            code: code("kr"),
            repository: komrade(),
            factory: name("komrade"),
        })
        .expect("written"),
        json!({
            "error": "code-taken",
            "code": "kr",
            "repository": "github.com/cruxy-eu/komrade",
            "factory": "komrade",
        })
    );
    assert_eq!(
        serde_json::to_value(DeclareFactoryError::NameTaken {
            name: name("kp"),
            factory: name("komrade"),
        })
        .expect("written"),
        json!({ "error": "name-taken", "name": "kp", "factory": "komrade" })
    );
    assert_eq!(
        serde_json::to_value(ChangeFactoryError::DirectoryTaken {
            directory: "/git/kp".into(),
            factory: name("kp"),
        })
        .expect("written"),
        json!({ "error": "directory-taken", "directory": "/git/kp", "factory": "kp" })
    );
    assert_eq!(
        serde_json::to_value(DeclareFactoryError::DirectoryUnusable {
            directory: "/etc/hosts".into(),
            reason: "it is a file".into(),
        })
        .expect("written"),
        json!({ "error": "directory-unusable", "directory": "/etc/hosts", "reason": "it is a file" })
    );
    assert_eq!(
        serde_json::to_value(RemoveFactoryError::NotKept {
            reason: "the disk is full".into(),
        })
        .expect("written"),
        json!({ "error": "not-kept", "reason": "the disk is full" })
    );
    assert_eq!(
        serde_json::to_value(RemoveFactoryError::UnknownFactory { name: name("gmq") })
            .expect("written"),
        json!({ "error": "unknown-factory", "name": "gmq" })
    );
    assert_eq!(
        serde_json::to_value(RemoveFactoryError::HasWorkspaces {
            factory: name("gmq"),
            workspaces: vec!["gmq/0.2/fix-links".parse().expect("an address")],
        })
        .expect("written"),
        json!({ "error": "has-workspaces", "factory": "gmq", "workspaces": ["gmq/0.2/fix-links"] })
    );
    assert_eq!(
        serde_json::to_value(RemoveFactoryError::WorkspacesNotKnown {
            factory: name("gmq"),
            reason: "they are being read".into(),
        })
        .expect("written"),
        json!({ "error": "workspaces-not-known", "factory": "gmq", "reason": "they are being read" })
    );
}

#[test]
fn how_a_machine_stands_on_the_mesh_says_its_state() {
    let written = [
        Mesh::Local,
        Mesh::Joining,
        Mesh::NotJoined {
            reason: "the endpoint could not start".into(),
        },
    ]
    .map(|mesh| {
        serde_json::to_value(DirectoryChange::MeshChanged { mesh }).expect("written")["mesh"].take()
    });

    assert_eq!(
        written,
        [
            json!({ "state": "local" }),
            json!({ "state": "joining" }),
            json!({ "state": "not-joined", "reason": "the endpoint could not start" }),
        ]
    );
}

/// Each operation on the machines and on the polling, as a client writes it and as the server reads it.
#[test]
fn the_operations_on_the_machines_and_the_polling_are_read_by_their_name() {
    let name = devbox().name;
    let ticket = PairingTicket::new("komrade1");
    let written = |operation: Result<serde_json::Value, _>| operation.expect("written");
    for (request, expected, read) in [
        (
            written(serde_json::to_value(OperationRequest::new(&PairMachine {}))),
            json!({ "operation": "pair-machine" }),
            FleetOperation::PairMachine(PairMachine {}),
        ),
        (
            written(serde_json::to_value(OperationRequest::new(&AddMachine {
                name: name.clone(),
                ticket: ticket.clone(),
            }))),
            json!({ "operation": "add-machine", "name": "devbox", "ticket": "komrade1" }),
            FleetOperation::AddMachine(AddMachine {
                name: name.clone(),
                ticket,
            }),
        ),
        (
            written(serde_json::to_value(OperationRequest::new(
                &ListMachines {},
            ))),
            json!({ "operation": "list-machines" }),
            FleetOperation::ListMachines(ListMachines {}),
        ),
        (
            written(serde_json::to_value(OperationRequest::new(
                &RemoveMachine { name: name.clone() },
            ))),
            json!({ "operation": "remove-machine", "name": "devbox" }),
            FleetOperation::RemoveMachine(RemoveMachine { name }),
        ),
        (
            written(serde_json::to_value(OperationRequest::new(
                &ChangePolling {
                    change: PollingChange::DisableGithub,
                },
            ))),
            json!({ "operation": "change-polling", "change": "disable-github" }),
            FleetOperation::ChangePolling(ChangePolling {
                change: PollingChange::DisableGithub,
            }),
        ),
    ] {
        assert_eq!(request, expected);
        assert_eq!(
            serde_json::from_value::<FleetOperation>(expected).expect("read"),
            read
        );
    }
}

#[test]
fn the_names_of_the_operations_are_those_of_every_variant() {
    let name_of = |operation: &FleetOperation| match operation {
        FleetOperation::DeclareFactory(_) => DeclareFactory::NAME,
        FleetOperation::ChangeFactory(_) => ChangeFactory::NAME,
        FleetOperation::RemoveFactory(_) => RemoveFactory::NAME,
        FleetOperation::PairMachine(_) => PairMachine::NAME,
        FleetOperation::AddMachine(_) => AddMachine::NAME,
        FleetOperation::ListMachines(_) => ListMachines::NAME,
        FleetOperation::RemoveMachine(_) => RemoveMachine::NAME,
        FleetOperation::ChangePolling(_) => ChangePolling::NAME,
    };
    let every = [
        json!({ "operation": "declare-factory", "name": "kp" }),
        json!({ "operation": "change-factory", "factory": "kp" }),
        json!({ "operation": "remove-factory", "factory": "kp" }),
        json!({ "operation": "pair-machine" }),
        json!({ "operation": "add-machine", "name": "devbox", "ticket": "komrade1" }),
        json!({ "operation": "list-machines" }),
        json!({ "operation": "remove-machine", "name": "devbox" }),
        json!({ "operation": "change-polling", "change": "start" }),
    ];

    let names: Vec<_> = every
        .into_iter()
        .map(|request| {
            let operation: FleetOperation = serde_json::from_value(request.clone()).expect("read");
            assert_eq!(request["operation"], name_of(&operation));
            name_of(&operation)
        })
        .collect();

    assert_eq!(names, FleetOperation::NAMES);
}

#[test]
fn the_answers_about_machines_and_health_have_their_form() {
    let listed = ListedMachine {
        machine: devbox(),
        reach: Reach::NotAsked,
    };
    let invitation = Invitation {
        ticket: PairingTicket::new("komrade1"),
        expires_in_secs: 600,
    };
    let health = Health {
        activity: Activity::Idle,
        github_polling: false,
    };

    let listed_json = json!({
        "name": "devbox",
        "id": "9a",
        "outbound": true,
        "inbound": false,
        "reach": "not-asked",
    });
    assert_eq!(serde_json::to_value(&listed).expect("written"), listed_json);
    assert_eq!(
        serde_json::from_value::<ListedMachine>(listed_json).expect("read"),
        listed
    );
    assert_eq!(
        serde_json::to_value(invitation).expect("written"),
        json!({ "ticket": "komrade1", "expires_in_secs": 600 })
    );
    assert_eq!(
        serde_json::to_value(health).expect("written"),
        json!({ "activity": "idle", "github_polling": false })
    );
}

#[test]
fn the_errors_about_machines_say_their_case() {
    let local = PairMachineError::OffMesh {
        error: OffMesh::Local,
    };

    assert!(local.to_string().contains("relay_url"));
    assert_eq!(
        serde_json::to_value(local).expect("written"),
        json!({ "error": "off-mesh", "mesh": { "state": "local" } })
    );
    assert_eq!(
        serde_json::to_value(AddMachineError::NameTaken {
            name: devbox().name
        })
        .expect("written"),
        json!({ "error": "name-taken", "name": "devbox" })
    );
    assert_eq!(
        serde_json::to_value(RemoveMachineError::UnknownMachine {
            name: devbox().name
        })
        .expect("written"),
        json!({ "error": "unknown-machine", "name": "devbox" })
    );
}

#[test]
fn neither_a_request_nor_an_answer_that_is_logged_has_the_text_of_a_ticket() {
    let ticket = PairingTicket::new("komrade1");
    let add = AddMachine {
        name: devbox().name,
        ticket: ticket.clone(),
    };
    let invitation = Invitation {
        ticket,
        expires_in_secs: 600,
    };

    for logged in [
        format!("{add:?}"),
        format!("{:?}", FleetOperation::AddMachine(add.clone())),
        format!("{invitation:?}"),
    ] {
        assert!(!logged.contains("komrade1"), "{logged}");
    }
}
