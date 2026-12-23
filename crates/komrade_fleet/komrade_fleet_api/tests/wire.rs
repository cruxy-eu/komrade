//! The JSON of the fleet on the control plane, fixed.

use std::collections::BTreeMap;

use komrade_control_api::OperationRequest;
use komrade_fleet_api::{
    ChangeFactory, ChangeFactoryError, DeclareFactory, DeclareFactoryError, Directory,
    DirectoryChange, Factory, FleetOperation, Machine, RemoveFactoryError,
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
    };
    let later = Directory {
        factories: vec![
            factory("beta", &[], "github.com/cruxy-eu/beta"),
            factory("komrade", &["kp"], "github.com/cruxy-eu/komrade"),
            factory("robin", &[], "github.com/cruxy-eu/robin"),
        ],
        ..earlier.clone()
    };

    let changes = earlier.changes_to(&later);
    let mut changed = earlier.clone();
    for change in changes.clone() {
        changed.apply(change);
    }

    assert_eq!(changes.len(), 3);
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
