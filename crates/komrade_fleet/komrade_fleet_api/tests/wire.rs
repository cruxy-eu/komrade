//! The JSON of the fleet on the control plane, fixed.

use komrade_control_api::OperationRequest;
use komrade_fleet_api::{
    ChangeFactory, ChangeFactoryError, DeclareFactory, DeclareFactoryError, Directory,
    DirectoryChange, Factory, FleetOperation, Machine, RemoveFactoryError,
};
use komrade_kernel::{FactoryName, MachineName};
use serde_json::json;

fn name(text: &str) -> FactoryName {
    FactoryName::new(text).expect("a factory name")
}

fn laptop() -> MachineName {
    MachineName::new("laptop").expect("a machine name")
}

fn factory(called: &str, aliases: &[&str], repository: &str) -> Factory {
    Factory {
        name: name(called),
        aliases: aliases.iter().copied().map(name).collect(),
        repositories: vec![repository.parse().expect("a repository")],
        hub: laptop(),
    }
}

#[test]
fn the_directory_is_its_machines_and_its_factories() {
    let directory = Directory {
        this_machine: laptop(),
        machines: vec![Machine { name: laptop() }],
        factories: vec![factory("komrade", &["kp"], "github.com/cruxy-eu/komrade")],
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
                "hub": "laptop",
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
fn the_operations_are_read_by_their_name() {
    let declared: FleetOperation = serde_json::from_value(json!({
        "operation": "declare-factory",
        "name": "komrade",
        "repositories": ["github.com/cruxy-eu/komrade"],
    }))
    .expect("read");
    let change = ChangeFactory {
        factory: name("kp"),
        aliases: Some(vec![]),
        repositories: None,
    };

    assert_eq!(
        declared,
        FleetOperation::DeclareFactory(DeclareFactory {
            name: name("komrade"),
            aliases: vec![],
            repositories: vec!["github.com/cruxy-eu/komrade".parse().expect("a repository")],
            hub: None,
        })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&change)).expect("written"),
        json!({ "operation": "change-factory", "factory": "kp", "aliases": [] })
    );
}

#[test]
fn the_errors_say_their_case() {
    assert_eq!(
        serde_json::to_value(DeclareFactoryError::NameTaken {
            name: name("kp"),
            factory: name("komrade"),
        })
        .expect("written"),
        json!({ "error": "name-taken", "name": "kp", "factory": "komrade" })
    );
    assert_eq!(
        serde_json::to_value(ChangeFactoryError::NoRepository).expect("written"),
        json!({ "error": "no-repository" })
    );
    assert_eq!(
        serde_json::to_value(RemoveFactoryError::UnknownFactory { name: name("gmq") })
            .expect("written"),
        json!({ "error": "unknown-factory", "name": "gmq" })
    );
}
