//! What the workspaces are told of the fleet: the factories that this daemon is the hub of.

use komrade_fleet::FleetDirectory;
use komrade_workspaces::HubFactory;

/// Every factory of `directory` whose hub is this machine, with its directory here.
pub(crate) fn hub_factories(directory: &FleetDirectory) -> Vec<HubFactory> {
    directory
        .factories()
        .filter(|factory| factory.hub() == directory.this_machine())
        .map(|factory| HubFactory {
            name: factory.name().clone(),
            aliases: factory.aliases().clone(),
            directory: directory
                .directory_of(factory.name())
                .map(|directory| directory.as_path().into()),
            repositories: factory.repositories().iter().cloned().collect(),
            default_repositories: factory.default_repositories().iter().cloned().collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use komrade_fleet::{Factory, FactoryDir, Machine, NamedRepositories};
    use komrade_kernel::{FactoryName, MachineName, NamedRepository};

    use super::*;

    #[test]
    fn the_factories_of_another_hub_are_left_out() {
        let laptop = MachineName::new("laptop").unwrap();
        let studio = MachineName::new("studio").unwrap();
        let platform: NamedRepository = "github.com/acme/platform".parse().unwrap();
        let docs: NamedRepository = "github.com/acme/docs".parse().unwrap();
        let named = |name: &str, hub: &MachineName| {
            Factory::new(
                FactoryName::new(name).unwrap(),
                BTreeSet::from([FactoryName::new(&format!("{name}-too")).unwrap()]),
                NamedRepositories::from_iter([platform.clone()]),
                hub.clone(),
            )
            .unwrap()
            .with_default_repositories(NamedRepositories::from_iter([docs.clone()]))
        };
        let mut directory = FleetDirectory::restore(
            laptop.clone(),
            [Machine::new(laptop.clone()), Machine::new(studio.clone())],
            [named("gmq", &studio)],
        )
        .unwrap();
        directory
            .declare(
                named("kp", &laptop),
                Some(FactoryDir::new("/git/kp").unwrap()),
            )
            .unwrap();

        let stated = hub_factories(&directory);

        assert_eq!(
            stated,
            [HubFactory {
                name: FactoryName::new("kp").unwrap(),
                aliases: BTreeSet::from([FactoryName::new("kp-too").unwrap()]),
                directory: Some("/git/kp".into()),
                repositories: BTreeSet::from([platform]),
                default_repositories: BTreeSet::from([docs]),
            }]
        );
    }
}
