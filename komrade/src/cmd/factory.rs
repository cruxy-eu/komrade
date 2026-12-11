//! `komrade factory`: the factories declared in the fleet directory.
//!
//! Every command asks the local daemon, through the feature `fleet` of its control plane.

use std::path::PathBuf;

use clap::Args;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_dirs::KomradeDirs;
use komrade_fleet_client::{
    ChangeFactory, DeclareFactory, Factory, FactoryName, FleetClient, MachineName, RemoveFactory,
    Repository,
};
use komrade_machine::prelude::*;

use crate::cmd::CmdError;

/// Arguments every `komrade factory` command takes.
#[derive(Args)]
pub struct FactoryArgs {
    /// The daemon's Unix socket [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,
}

/// Arguments for `komrade factory add`.
#[derive(Args)]
pub struct FactoryAddArgs {
    /// What to call the factory, as `komrade`
    pub name: String,

    /// A repository it works on, by the URL of a remote or as `github.com/owner/name`. One at least.
    #[arg(long = "repo", required = true)]
    pub repositories: Vec<String>,

    /// Another name that finds it
    #[arg(long = "alias")]
    pub aliases: Vec<String>,

    /// The machine its state lives on [default: this machine]
    #[arg(long)]
    pub hub: Option<String>,

    #[command(flatten)]
    pub daemon: FactoryArgs,
}

/// Arguments for `komrade factory set`.
#[derive(Args)]
pub struct FactorySetArgs {
    /// The factory, by its name or an alias
    pub factory: String,

    /// The repositories it works on, in place of the ones it has
    #[arg(long = "repo")]
    pub repositories: Vec<String>,

    /// The other names that find it, in place of the ones it has
    #[arg(long = "alias", conflicts_with = "no_aliases")]
    pub aliases: Vec<String>,

    /// Take every alias away
    #[arg(long)]
    pub no_aliases: bool,

    #[command(flatten)]
    pub daemon: FactoryArgs,
}

/// Arguments for `komrade factory rm`.
#[derive(Args)]
pub struct FactoryRmArgs {
    /// The factory, by its name or an alias
    pub factory: String,

    #[command(flatten)]
    pub daemon: FactoryArgs,
}

/// The fleet of the daemon on `socket`, or on the default socket.
fn fleet(socket: Option<PathBuf>) -> Result<(FleetClient, PathBuf), CmdError> {
    let socket = socket
        .or_else(|| {
            KomradeDirs::from_env()
                .ok()
                .map(|dirs| dirs.socket("daemon"))
        })
        .ok_or_raise(|| CmdError::failed("No location for the daemon socket; pass --socket"))?;
    let control = ControlClient::new(ControlClientConfiguration::new(socket.clone()))
        .or_raise(|| CmdError::failed("Failed to create the client of the daemon"))?;
    Ok((FleetClient::new(control), socket))
}

/// What a failure to reach the daemon on `socket` is, in words.
fn unsent(socket: &std::path::Path, error: &SendError) -> CmdError {
    match error {
        SendError::Unreachable => no_daemon(socket),
        error => CmdError::failed(error.to_string()),
    }
}

fn no_daemon(socket: &std::path::Path) -> CmdError {
    CmdError::failed(format!(
        "No komrade daemon running (nothing listening on {}). Start one with `komrade daemon`.",
        socket.display()
    ))
}

fn factory_name(text: &str) -> Result<FactoryName, CmdError> {
    FactoryName::new(text).or_raise(|| CmdError::failed(format!("`{text}` is no factory name")))
}

/// The repository that `text` names: the URL of a remote, or `host/owner/name`.
fn repository(text: &str) -> Result<Repository, CmdError> {
    Repository::from_remote_url(text)
        .or_else(|_| text.parse())
        .or_raise(|| CmdError::failed(format!("`{text}` names no repository")))
}

fn names(texts: &[String]) -> Result<Vec<FactoryName>, CmdError> {
    texts.iter().map(|text| factory_name(text)).collect()
}

fn repositories(texts: &[String]) -> Result<Vec<Repository>, CmdError> {
    texts.iter().map(|text| repository(text)).collect()
}

/// One line of a factory: its name, its aliases, its repositories and its hub.
fn line(factory: &Factory) -> String {
    let mut line = factory.name.to_string();
    if !factory.aliases.is_empty() {
        let aliases: Vec<String> = factory.aliases.iter().map(ToString::to_string).collect();
        line.push_str(&format!(" ({})", aliases.join(", ")));
    }
    let repositories: Vec<String> = factory
        .repositories
        .iter()
        .map(ToString::to_string)
        .collect();
    format!("{line}  {}  hub {}", repositories.join(", "), factory.hub)
}

/// Declare a factory.
pub async fn factory_add(args: FactoryAddArgs) -> Result<(), CmdError> {
    let declare = DeclareFactory {
        name: factory_name(&args.name)?,
        aliases: names(&args.aliases)?,
        repositories: repositories(&args.repositories)?,
        hub: args
            .hub
            .as_deref()
            .map(|hub| {
                MachineName::new(hub)
                    .or_raise(|| CmdError::failed(format!("`{hub}` is no machine name")))
            })
            .transpose()?,
    };
    let (fleet, socket) = fleet(args.daemon.socket)?;
    let declared = fleet
        .declare_factory(declare)
        .await
        .map_err(|error| unsent(&socket, &error))?;
    match declared {
        Ok(factory) => println!("Declared {}", line(&factory)),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Change a factory's repositories or aliases.
pub async fn factory_set(args: FactorySetArgs) -> Result<(), CmdError> {
    let aliases = if args.no_aliases {
        Some(Vec::new())
    } else if args.aliases.is_empty() {
        None
    } else {
        Some(names(&args.aliases)?)
    };
    let repositories = if args.repositories.is_empty() {
        None
    } else {
        Some(repositories(&args.repositories)?)
    };
    if aliases.is_none() && repositories.is_none() {
        bail!(CmdError::failed(
            "Nothing to change: name --repo, --alias or --no-aliases"
        ));
    }
    let change = ChangeFactory {
        factory: factory_name(&args.factory)?,
        aliases,
        repositories,
    };
    let (fleet, socket) = fleet(args.daemon.socket)?;
    let changed = fleet
        .change_factory(change)
        .await
        .map_err(|error| unsent(&socket, &error))?;
    match changed {
        Ok(factory) => println!("Changed {}", line(&factory)),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Print the factories of the fleet.
pub async fn factory_list(args: FactoryArgs) -> Result<(), CmdError> {
    let (fleet, socket) = fleet(args.socket)?;
    let directory = fleet.directory().await.map_err(|error| match error {
        StreamError::Unreachable => no_daemon(&socket),
        error => CmdError::failed(error.to_string()),
    })?;
    if directory.factories.is_empty() {
        println!("No factories. Declare one with `komrade factory add <name> --repo <url>`.");
        return Ok(());
    }
    for factory in &directory.factories {
        println!("{}", line(factory));
    }
    Ok(())
}

/// Remove a factory.
pub async fn factory_rm(args: FactoryRmArgs) -> Result<(), CmdError> {
    let remove = RemoveFactory {
        factory: factory_name(&args.factory)?,
    };
    let (fleet, socket) = fleet(args.daemon.socket)?;
    let removed = fleet
        .remove_factory(remove)
        .await
        .map_err(|error| unsent(&socket, &error))?;
    match removed {
        Ok(factory) => println!("Removed {}", factory.name),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_a_remote_or_its_text() {
        let komrade: Repository = "github.com/cruxy-eu/komrade".parse().unwrap();

        assert_eq!(
            repository("git@github.com:cruxy-eu/komrade.git").unwrap(),
            komrade
        );
        assert_eq!(
            repository("https://github.com/cruxy-eu/komrade").unwrap(),
            komrade
        );
        assert_eq!(repository("github.com/cruxy-eu/komrade").unwrap(), komrade);
        assert!(repository("komrade").is_err());
    }

    #[tokio::test]
    async fn fails_clearly_when_no_daemon_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");

        let err = factory_list(FactoryArgs {
            socket: Some(socket.clone()),
        })
        .await
        .unwrap_err();

        let CmdError::Failed(message) = &*err;
        assert!(
            message.starts_with(&format!(
                "No komrade daemon running (nothing listening on {})",
                socket.display()
            )),
            "{message}"
        );
    }
}
