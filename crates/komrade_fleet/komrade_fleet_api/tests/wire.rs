//! The JSON of the fleet on the control plane, fixed.

use std::collections::BTreeMap;

use komrade_control_api::{AnyOperation, Operation, OperationRequest};
use komrade_fleet_api::{
    Activity, AddMachine, AddMachineError, ChangeFactory, ChangeFactoryError, ChangePolling,
    ChangeProject, ChangeProjectError, DeclareFactory, DeclareFactoryError, DeclareProject,
    DeclareProjectError, Directory, DirectoryChange, Factory, FleetOperation, Health, Invitation,
    ListMachines, ListedMachine, Machine, Mesh, OffMesh, PairMachine, PairMachineError,
    PairedMachine, PairingTicket, PollingChange, Project, Reach, RemoveFactory, RemoveFactoryError,
    RemoveMachine, RemoveMachineError, RemoveProject, RemoveProjectError,
};
use komrade_kernel::{FactoryName, MachineName, ProjectName, Repository, RepositoryCode};
use serde_json::json;

fn name(text: &str) -> ProjectName {
    ProjectName::new(text).expect("a project name")
}

fn factory_name(text: &str) -> FactoryName {
    FactoryName::new(text).expect("a factory name")
}

fn factory(called: &str, aliases: &[&str]) -> Factory {
    Factory {
        name: factory_name(called),
        aliases: aliases.iter().copied().map(factory_name).collect(),
        hub: laptop(),
    }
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

fn project(called: &str, aliases: &[&str], repository: &str) -> Project {
    Project {
        name: name(called),
        factory: factory_name("acme"),
        aliases: aliases.iter().copied().map(name).collect(),
        repositories: vec![repository.parse().expect("a repository")],
        default_repositories: vec![],
        codes: BTreeMap::new(),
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
fn the_directory_is_its_machines_its_factories_and_its_projects() {
    let directory = Directory {
        this_machine: laptop(),
        me: "tom".parse().expect("a name"),
        machines: vec![Machine { name: laptop() }],
        factories: vec![factory("acme", &["ac"])],
        projects: vec![Project {
            default_repositories: vec!["github.com/cruxy-eu/komrade".parse().expect("one")],
            codes: BTreeMap::from([(komrade(), code("kr"))]),
            directory: Some("/git/cruxy/komrade".into()),
            ..project("komrade", &["kp"], "github.com/cruxy-eu/komrade")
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
            "me": "tom",
            "machines": [{ "name": "laptop" }],
            "factories": [{ "name": "acme", "aliases": ["ac"], "hub": "laptop" }],
            "projects": [{
                "name": "komrade",
                "factory": "acme",
                "aliases": ["kp"],
                "repositories": ["github.com/cruxy-eu/komrade"],
                "default_repositories": ["github.com/cruxy-eu/komrade"],
                "codes": { "github.com/cruxy-eu/komrade": "kr" },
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
fn a_change_of_the_directory_says_which_project_it_is_about() {
    let changed = DirectoryChange::ProjectChanged {
        project: project("gmq", &[], "github.com/cruxy/gaslightmq"),
    };
    let removed = DirectoryChange::ProjectRemoved { name: name("gmq") };

    assert_eq!(
        serde_json::to_value(&changed).expect("written"),
        json!({
            "change": "project-changed",
            "project": {
                "name": "gmq",
                "factory": "acme",
                "aliases": [],
                "repositories": ["github.com/cruxy/gaslightmq"],
            },
        })
    );
    assert_eq!(
        serde_json::to_value(&removed).expect("written"),
        json!({ "change": "project-removed", "name": "gmq" })
    );
}

#[test]
fn a_change_of_the_directory_says_which_factory_it_is_about() {
    let changed = DirectoryChange::FactoryChanged {
        factory: factory("acme", &[]),
    };
    let removed = DirectoryChange::FactoryRemoved {
        name: factory_name("acme"),
    };

    assert_eq!(
        serde_json::to_value(&changed).expect("written"),
        json!({
            "change": "factory-changed",
            "factory": { "name": "acme", "aliases": [], "hub": "laptop" },
        })
    );
    assert_eq!(
        serde_json::to_value(&removed).expect("written"),
        json!({ "change": "factory-removed", "name": "acme" })
    );
}

#[test]
fn changes_keep_the_projects_by_name() {
    let mut directory = Directory {
        this_machine: laptop(),
        me: "tom".parse().expect("a name"),
        machines: vec![Machine { name: laptop() }],
        factories: vec![factory("acme", &[])],
        projects: vec![project("komrade", &[], "github.com/cruxy-eu/komrade")],
        mesh: Mesh::Local,
    };

    directory.apply(DirectoryChange::ProjectChanged {
        project: project("gmq", &[], "github.com/cruxy/gaslightmq"),
    });
    directory.apply(DirectoryChange::ProjectChanged {
        project: project("komrade", &["kp"], "github.com/cruxy-eu/komrade"),
    });
    directory.apply(DirectoryChange::ProjectRemoved { name: name("gmq") });

    assert_eq!(
        directory.projects,
        [project("komrade", &["kp"], "github.com/cruxy-eu/komrade")]
    );
    assert_eq!(
        directory.project(&name("kp")).map(|project| &project.name),
        Some(&name("komrade"))
    );
}

#[test]
fn the_changes_to_a_later_directory_make_it() {
    let earlier = Directory {
        this_machine: laptop(),
        me: "tom".parse().expect("a name"),
        machines: vec![Machine { name: laptop() }],
        factories: vec![factory("acme", &[]), factory("home", &[])],
        projects: vec![
            project("gmq", &[], "github.com/cruxy/gaslightmq"),
            project("komrade", &[], "github.com/cruxy-eu/komrade"),
            project("robin", &[], "github.com/cruxy-eu/robin"),
        ],
        mesh: Mesh::Joining,
    };
    let later = Directory {
        factories: vec![factory("acme", &["ac"]), factory("cruxy", &[])],
        projects: vec![
            Project {
                factory: factory_name("cruxy"),
                ..project("beta", &[], "github.com/cruxy-eu/beta")
            },
            project("komrade", &["kp"], "github.com/cruxy-eu/komrade"),
            project("robin", &[], "github.com/cruxy-eu/robin"),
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

    assert_eq!(changes.len(), 7);
    assert_eq!(changed, later);
    assert_eq!(later.changes_to(&later), []);
    assert_eq!(
        later.factory(&factory_name("ac")),
        Some(&factory("acme", &["ac"]))
    );
    let of_acme: Vec<_> = later.projects_of(&factory_name("acme")).collect();
    assert_eq!(of_acme, [&later.projects[1], &later.projects[2]]);
}

#[test]
fn the_operations_are_read_by_their_name() {
    let declared: FleetOperation = serde_json::from_value(json!({
        "operation": "declare-project",
        "name": "komrade",
        "factory": "ac",
        "repositories": ["github.com/cruxy-eu/komrade", "git@github.com:cruxy-eu/docs.git"],
        "codes": { "github.com/cruxy-eu/komrade": "kr" },
        "directory": "/git/cruxy/komrade",
    }))
    .expect("read");
    let change = ChangeProject {
        project: name("kp"),
        factory: None,
        aliases: Some(vec![]),
        repositories: None,
        default_repositories: None,
        codes: BTreeMap::new(),
        directory: None,
    };
    let coded = ChangeProject {
        aliases: None,
        codes: BTreeMap::from([
            (komrade(), Some(code("kr"))),
            ("github.com/cruxy-eu/docs".parse().expect("one"), None),
        ]),
        ..change.clone()
    };
    let to_all = ChangeProject {
        aliases: None,
        default_repositories: Some(vec![]),
        ..change.clone()
    };

    assert_eq!(
        declared,
        FleetOperation::DeclareProject(DeclareProject {
            name: name("komrade"),
            factory: Some(factory_name("ac")),
            aliases: vec![],
            repositories: [
                "github.com/cruxy-eu/komrade",
                "git@github.com:cruxy-eu/docs.git"
            ]
            .map(|text| text.parse().expect("a repository"))
            .into(),
            default_repositories: vec![],
            codes: BTreeMap::from([(komrade(), code("kr"))]),
            directory: Some("/git/cruxy/komrade".into()),
        })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&change)).expect("written"),
        json!({ "operation": "change-project", "project": "kp", "aliases": [] })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&to_all)).expect("written"),
        json!({ "operation": "change-project", "project": "kp", "default_repositories": [] })
    );
    let moved = ChangeProject {
        aliases: None,
        factory: Some(factory_name("home")),
        ..change.clone()
    };
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&moved)).expect("written"),
        json!({ "operation": "change-project", "project": "kp", "factory": "home" })
    );
    let coded_json = json!({
        "operation": "change-project",
        "project": "kp",
        "codes": { "github.com/cruxy-eu/docs": null, "github.com/cruxy-eu/komrade": "kr" },
    });
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&coded)).expect("written"),
        coded_json
    );
    assert_eq!(
        serde_json::from_value::<FleetOperation>(coded_json).expect("read"),
        FleetOperation::ChangeProject(coded)
    );
}

#[test]
fn the_operations_on_the_factories_are_read_by_their_name() {
    let written = |operation: Result<serde_json::Value, _>| operation.expect("written");
    let declare = DeclareFactory {
        name: factory_name("acme"),
        aliases: vec![factory_name("ac")],
        hub: Some(laptop()),
    };
    let change = ChangeFactory {
        factory: factory_name("ac"),
        aliases: Some(vec![]),
    };
    let remove = RemoveFactory {
        factory: factory_name("acme"),
    };
    for (request, expected, read) in [
        (
            written(serde_json::to_value(OperationRequest::new(&declare))),
            json!({ "operation": "declare-factory", "name": "acme", "aliases": ["ac"], "hub": "laptop" }),
            FleetOperation::DeclareFactory(declare),
        ),
        (
            written(serde_json::to_value(OperationRequest::new(&change))),
            json!({ "operation": "change-factory", "factory": "ac", "aliases": [] }),
            FleetOperation::ChangeFactory(change),
        ),
        (
            written(serde_json::to_value(OperationRequest::new(&remove))),
            json!({ "operation": "remove-factory", "factory": "acme" }),
            FleetOperation::RemoveFactory(remove),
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
fn the_errors_about_factories_say_their_case() {
    let written = |error: Result<serde_json::Value, _>| error.expect("written");
    let acme = || factory_name("acme");

    assert_eq!(
        [
            written(serde_json::to_value(DeclareFactoryError::NameTaken {
                name: factory_name("ac"),
                factory: acme(),
            })),
            written(serde_json::to_value(DeclareFactoryError::UnknownHub {
                hub: laptop(),
            })),
            written(serde_json::to_value(ChangeFactoryError::AliasIsName)),
            written(serde_json::to_value(RemoveFactoryError::UnknownFactory {
                name: acme(),
            })),
            written(serde_json::to_value(RemoveFactoryError::HasProjects {
                factory: acme(),
                projects: vec![name("kp")],
            })),
            written(serde_json::to_value(DeclareProjectError::NoFactory)),
            written(serde_json::to_value(DeclareProjectError::FactoryNotNamed {
                factories: vec![acme(), factory_name("home")],
            })),
            written(serde_json::to_value(DeclareProjectError::UnknownFactory {
                name: acme(),
            })),
            written(serde_json::to_value(ChangeProjectError::AnotherHub {
                project: name("kp"),
                hub: laptop(),
                factory: acme(),
                factory_hub: devbox().name,
            })),
        ],
        [
            json!({ "error": "name-taken", "name": "ac", "factory": "acme" }),
            json!({ "error": "unknown-hub", "hub": "laptop" }),
            json!({ "error": "alias-is-name" }),
            json!({ "error": "unknown-factory", "name": "acme" }),
            json!({ "error": "has-projects", "factory": "acme", "projects": ["kp"] }),
            json!({ "error": "no-factory" }),
            json!({ "error": "factory-not-named", "factories": ["acme", "home"] }),
            json!({ "error": "unknown-factory", "name": "acme" }),
            json!({
                "error": "another-hub",
                "project": "kp",
                "hub": "laptop",
                "factory": "acme",
                "factory_hub": "devbox",
            }),
        ]
    );
}

#[test]
fn the_errors_say_their_case() {
    assert_eq!(
        serde_json::to_value(ChangeProjectError::NoCode {
            repository: komrade(),
        })
        .expect("written"),
        json!({ "error": "no-code", "repository": "github.com/cruxy-eu/komrade" })
    );
    assert_eq!(
        serde_json::to_value(ChangeProjectError::CodeTaken {
            code: code("kr"),
            repository: komrade(),
            project: name("komrade"),
        })
        .expect("written"),
        json!({
            "error": "code-taken",
            "code": "kr",
            "repository": "github.com/cruxy-eu/komrade",
            "project": "komrade",
        })
    );
    assert_eq!(
        serde_json::to_value(DeclareProjectError::NameTaken {
            name: name("kp"),
            project: name("komrade"),
        })
        .expect("written"),
        json!({ "error": "name-taken", "name": "kp", "project": "komrade" })
    );
    assert_eq!(
        serde_json::to_value(ChangeProjectError::DirectoryTaken {
            directory: "/git/kp".into(),
            project: name("kp"),
        })
        .expect("written"),
        json!({ "error": "directory-taken", "directory": "/git/kp", "project": "kp" })
    );
    assert_eq!(
        serde_json::to_value(DeclareProjectError::DirectoryUnusable {
            directory: "/etc/hosts".into(),
            reason: "it is a file".into(),
        })
        .expect("written"),
        json!({ "error": "directory-unusable", "directory": "/etc/hosts", "reason": "it is a file" })
    );
    assert_eq!(
        serde_json::to_value(RemoveProjectError::NotKept {
            reason: "the disk is full".into(),
        })
        .expect("written"),
        json!({ "error": "not-kept", "reason": "the disk is full" })
    );
    assert_eq!(
        serde_json::to_value(RemoveProjectError::UnknownProject { name: name("gmq") })
            .expect("written"),
        json!({ "error": "unknown-project", "name": "gmq" })
    );
    assert_eq!(
        serde_json::to_value(RemoveProjectError::HasWorkspaces {
            project: name("gmq"),
            workspaces: vec!["gmq/0.2/fix-links".parse().expect("an address")],
        })
        .expect("written"),
        json!({ "error": "has-workspaces", "project": "gmq", "workspaces": ["gmq/0.2/fix-links"] })
    );
    assert_eq!(
        serde_json::to_value(RemoveProjectError::WorkspacesNotKnown {
            project: name("gmq"),
            reason: "they are being read".into(),
        })
        .expect("written"),
        json!({ "error": "workspaces-not-known", "project": "gmq", "reason": "they are being read" })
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
        FleetOperation::DeclareProject(_) => DeclareProject::NAME,
        FleetOperation::ChangeProject(_) => ChangeProject::NAME,
        FleetOperation::RemoveProject(_) => RemoveProject::NAME,
        FleetOperation::PairMachine(_) => PairMachine::NAME,
        FleetOperation::AddMachine(_) => AddMachine::NAME,
        FleetOperation::ListMachines(_) => ListMachines::NAME,
        FleetOperation::RemoveMachine(_) => RemoveMachine::NAME,
        FleetOperation::ChangePolling(_) => ChangePolling::NAME,
    };
    let every = [
        json!({ "operation": "declare-factory", "name": "acme" }),
        json!({ "operation": "change-factory", "factory": "acme" }),
        json!({ "operation": "remove-factory", "factory": "acme" }),
        json!({ "operation": "declare-project", "name": "kp" }),
        json!({ "operation": "change-project", "project": "kp" }),
        json!({ "operation": "remove-project", "project": "kp" }),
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
