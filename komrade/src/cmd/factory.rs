//! `komrade factory`: the factories declared in the fleet directory, each with its projects.
//!
//! Every command asks the local daemon, through the feature `fleet` of its control plane.

use clap::Args;
use komrade_fleet_client::{
    ChangeFactory, DeclareFactory, Directory, Factory, FactoryName, MachineName, RemoveFactory,
};
use komrade_machine::prelude::*;

use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::machine::answer;
use crate::cmd::project;

/// Arguments for `komrade factory add`.
#[derive(Args)]
pub struct FactoryAddArgs {
    /// What to call the factory, as `acme`
    pub name: String,

    /// Another name that finds it
    #[arg(long = "alias")]
    pub aliases: Vec<String>,

    /// The machine that its state lives on, with that of its projects [default: this machine]
    #[arg(long)]
    pub hub: Option<String>,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade factory show`.
#[derive(Args)]
pub struct FactoryShowArgs {
    /// The factory, by its name or an alias
    pub factory: String,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade factory set`.
#[derive(Args)]
pub struct FactorySetArgs {
    /// The factory, by its name or an alias
    pub factory: String,

    /// The other names that find it, in place of the ones it has
    #[arg(long = "alias", conflicts_with = "no_aliases")]
    pub aliases: Vec<String>,

    /// Take every alias away
    #[arg(long)]
    pub no_aliases: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade factory rm`.
#[derive(Args)]
pub struct FactoryRmArgs {
    /// The factory, by its name or an alias
    pub factory: String,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

pub(super) fn factory_name(text: &str) -> Result<FactoryName, CmdError> {
    FactoryName::new(text).or_raise(|| CmdError::failed(format!("`{text}` is no factory name")))
}

fn names(texts: &[String]) -> Result<Vec<FactoryName>, CmdError> {
    texts.iter().map(|text| factory_name(text)).collect()
}

/// One line of a factory: its name, its aliases and its hub.
fn line(factory: &Factory) -> String {
    let mut line = factory.name.to_string();
    if !factory.aliases.is_empty() {
        let aliases: Vec<String> = factory.aliases.iter().map(ToString::to_string).collect();
        line.push_str(&format!(" ({})", aliases.join(", ")));
    }
    line.push_str(&format!("  hub {}", factory.hub));
    line
}

/// The factories of `directory`, a line for each with the names of its projects.
fn list(directory: &Directory) -> Vec<String> {
    let of = |factory: &Factory| {
        let projects: Vec<String> = directory
            .projects_of(&factory.name)
            .map(|project| project.name.to_string())
            .collect();
        match projects.as_slice() {
            [] => line(factory),
            projects => format!("{}  projects {}", line(factory), projects.join(", ")),
        }
    };
    directory.factories.iter().map(of).collect()
}

/// The factory `factory` of `directory`, and under it a line for each of its projects.
fn show(directory: &Directory, factory: &Factory) -> Vec<String> {
    let projects = directory
        .projects_of(&factory.name)
        .map(|project| format!("  {}", project::line(project)));
    std::iter::once(line(factory)).chain(projects).collect()
}

/// The operation that `args` ask for.
fn declaration(args: &FactoryAddArgs) -> Result<DeclareFactory, CmdError> {
    let hub = args.hub.as_deref().map(|hub| {
        MachineName::new(hub).or_raise(|| CmdError::failed(format!("`{hub}` is no machine name")))
    });
    Ok(DeclareFactory {
        name: factory_name(&args.name)?,
        aliases: names(&args.aliases)?,
        hub: hub.transpose()?,
    })
}

/// The operation that `args` ask for, which changes something.
fn change(args: &FactorySetArgs) -> Result<ChangeFactory, CmdError> {
    let aliases = if args.no_aliases {
        Vec::new()
    } else if args.aliases.is_empty() {
        bail!(CmdError::failed(
            "Nothing to change: name --alias or --no-aliases"
        ));
    } else {
        names(&args.aliases)?
    };
    Ok(ChangeFactory {
        factory: factory_name(&args.factory)?,
        aliases: Some(aliases),
    })
}

async fn directory(daemon: &ControlPlane) -> Result<Directory, CmdError> {
    let directory = daemon.fleet().directory().await;
    directory.map_err(|error| daemon.unread(&error).into())
}

/// Declare a factory.
pub async fn factory_add(args: FactoryAddArgs) -> Result<(), CmdError> {
    let declare = declaration(&args)?;
    let daemon = ControlPlane::at(args.daemon)?;
    let factory = answer(&daemon, daemon.fleet().declare_factory(declare).await)?;
    println!("Declared {}", line(&factory));
    Ok(())
}

/// Change the aliases of a factory.
pub async fn factory_set(args: FactorySetArgs) -> Result<(), CmdError> {
    let change = change(&args)?;
    let daemon = ControlPlane::at(args.daemon)?;
    let factory = answer(&daemon, daemon.fleet().change_factory(change).await)?;
    println!("Changed {}", line(&factory));
    Ok(())
}

/// Print the factories of the fleet, each with its projects.
pub async fn factory_list(args: SocketArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args)?;
    let directory = directory(&daemon).await?;
    if directory.factories.is_empty() {
        println!("No factories. Declare one with `komrade factory add <name>`.");
    }
    for line in list(&directory) {
        println!("{line}");
    }
    Ok(())
}

/// Print one factory with its projects.
pub async fn factory_show(args: FactoryShowArgs) -> Result<(), CmdError> {
    let name = factory_name(&args.factory)?;
    let daemon = ControlPlane::at(args.daemon)?;
    let directory = directory(&daemon).await?;
    let Some(factory) = directory.factory(&name) else {
        bail!(CmdError::failed(format!("no factory is called `{name}`")));
    };
    for line in show(&directory, factory) {
        println!("{line}");
    }
    Ok(())
}

/// Remove a factory.
pub async fn factory_rm(args: FactoryRmArgs) -> Result<(), CmdError> {
    let remove = RemoveFactory {
        factory: factory_name(&args.factory)?,
    };
    let daemon = ControlPlane::at(args.daemon)?;
    let factory = answer(&daemon, daemon.fleet().remove_factory(remove).await)?;
    println!("Removed {}", factory.name);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use komrade_fleet_client::{Mesh, Project};

    use super::*;

    fn factory(name: &str, aliases: &[&str]) -> Factory {
        Factory {
            name: name.parse().unwrap(),
            aliases: aliases.iter().map(|it| it.parse().unwrap()).collect(),
            hub: "laptop".parse().unwrap(),
        }
    }

    fn project(name: &str, factory: &str) -> Project {
        Project {
            name: name.parse().unwrap(),
            factory: factory.parse().unwrap(),
            aliases: vec![],
            repositories: vec![],
            default_repositories: vec![],
            codes: BTreeMap::new(),
            directory: Some(format!("/git/{name}").into()),
        }
    }

    #[test]
    fn a_factory_is_listed_and_shown_with_its_projects() {
        let directory = Directory {
            this_machine: "laptop".parse().unwrap(),
            machines: vec![],
            factories: vec![factory("acme", &["ac"]), factory("home", &[])],
            projects: vec![project("gadgets", "acme"), project("platform", "acme")],
            mesh: Mesh::Local,
        };

        assert_eq!(
            list(&directory),
            [
                "acme (ac)  hub laptop  projects gadgets, platform",
                "home  hub laptop"
            ]
        );
        assert_eq!(
            show(&directory, &directory.factories[0]),
            [
                "acme (ac)  hub laptop",
                "  gadgets  /git/gadgets",
                "  platform  /git/platform"
            ]
        );
    }

    #[test]
    fn a_change_replaces_the_aliases_or_takes_them_away() {
        let args = |aliases: &[&str], no_aliases| FactorySetArgs {
            factory: "acme".to_owned(),
            aliases: aliases.iter().map(ToString::to_string).collect(),
            no_aliases,
            daemon: SocketArgs::default(),
        };
        let aliases = |args| change(&args).unwrap().aliases;

        assert_eq!(
            aliases(args(&["ac"], false)),
            Some(vec!["ac".parse().unwrap()])
        );
        assert_eq!(aliases(args(&[], true)), Some(vec![]));
        assert!(change(&args(&[], false)).is_err());
    }
}
