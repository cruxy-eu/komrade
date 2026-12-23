//! `komrade factory`: the factories declared in the fleet directory.
//!
//! Every command asks the local daemon, through the feature `fleet` of its control plane.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::Args;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_fleet_client::{
    ChangeFactory, DeclareFactory, Factory, FactoryName, FleetClient, MachineName, NamedRepository,
    RemoveFactory, Repository, RepositoryCode,
};
use komrade_machine::prelude::*;

use crate::cmd::CmdError;
use crate::cmd::local_daemon::{daemon_socket, no_daemon, silent, unanswered};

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

    /// Its directory on this machine, made when it is not there. Everything below it is the factory's
    /// [default: a directory of its name below `workspaces_root` in `[daemon]`]
    #[arg(long = "dir")]
    pub directory: Option<PathBuf>,

    /// A repository it works on, by the URL of a remote or as `github.com/owner/name`, next to those of the clones
    /// in its directory
    #[arg(long = "repo")]
    pub repositories: Vec<String>,

    /// A repository that a new workspace takes when none is named, written as for --repo. It is the factory's too
    /// [default: every repository of the factory]
    #[arg(long = "default")]
    pub default_repositories: Vec<String>,

    /// The code of a repository, as `kp=github.com/owner/name`, with which a pull request of it is shown as `kp#13`:
    /// a lowercase letter, then lowercase letters, digits and `-`, at most 16. No other repository of the fleet has it
    #[arg(long = "code", value_name = "CODE=REPO")]
    pub codes: Vec<String>,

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

    /// Its directory on this machine, made when it is not there. The one it had stays on disk
    #[arg(long = "dir")]
    pub directory: Option<PathBuf>,

    /// The repositories that are named for it, in place of the ones that were. Those that --default named stay
    #[arg(long = "repo")]
    pub repositories: Vec<String>,

    /// The repositories that a new workspace takes when none is named, in place of the ones it took. They are the
    /// factory's too
    #[arg(long = "default", conflicts_with = "no_default")]
    pub default_repositories: Vec<String>,

    /// Have a new workspace take every repository of the factory again
    #[arg(long)]
    pub no_default: bool,

    /// The code of a repository, as `kp=github.com/owner/name`, in place of the one it had. The other repositories
    /// keep theirs
    #[arg(long = "code", value_name = "CODE=REPO")]
    pub codes: Vec<String>,

    /// A repository that has no code any more
    #[arg(long = "no-code", value_name = "REPO")]
    pub no_codes: Vec<String>,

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
    let socket = daemon_socket(socket)?;
    let control = ControlClient::new(ControlClientConfiguration::new(socket.clone()))
        .or_raise(|| CmdError::failed("Failed to create the client of the daemon"))?;
    Ok((FleetClient::new(control), socket))
}

/// What a failure to reach the daemon on `socket` is, in words.
fn unsent(socket: &std::path::Path, error: &SendError) -> CmdError {
    match error {
        SendError::Unreachable => no_daemon(socket),
        SendError::Unanswered { .. } => unanswered(socket),
        error => CmdError::failed(error.to_string()),
    }
}

fn factory_name(text: &str) -> Result<FactoryName, CmdError> {
    FactoryName::new(text).or_raise(|| CmdError::failed(format!("`{text}` is no factory name")))
}

/// The repository that `text` names: the URL of a remote, or `host/owner/name`. A text that names none is not
/// repeated, because it may hold a password.
fn repository(text: &str) -> Result<NamedRepository, CmdError> {
    text.parse::<NamedRepository>().map_err(|error| {
        CmdError::failed(format!(
            "A repository that is named cannot be read: {error}"
        ))
        .into()
    })
}

fn names(texts: &[String]) -> Result<Vec<FactoryName>, CmdError> {
    texts.iter().map(|text| factory_name(text)).collect()
}

fn repositories(texts: &[String]) -> Result<Vec<NamedRepository>, CmdError> {
    texts.iter().map(|text| repository(text)).collect()
}

/// The repository that each of `texts` gives a code, as `kp=github.com/owner/name`. A text that cannot be read is not
/// repeated, as for a [`repository`].
fn codes(texts: &[String]) -> Result<BTreeMap<Repository, RepositoryCode>, CmdError> {
    let mut codes = BTreeMap::new();
    for text in texts {
        let Some((code, named)) = text.split_once('=') else {
            bail!(CmdError::failed(
                "A code is given as `<code>=<repository>`: `--code kp=github.com/owner/name`"
            ));
        };
        let code =
            RepositoryCode::new(code).map_err(|error| CmdError::failed(error.to_string()))?;
        let repository = repository(named)?.repository().clone();
        if codes.contains_key(&repository) {
            bail!(CmdError::failed(format!(
                "`{repository}` is given two codes, and it has one"
            )));
        }
        codes.insert(repository, code);
    }
    Ok(codes)
}

/// The absolute path of `directory`, which the daemon does not run in. A `..` in it goes up as it does on disk.
fn absolute(directory: &Path) -> Result<PathBuf, CmdError> {
    let failed = || CmdError::failed(format!("`{}` is no directory", directory.display()));
    let path = std::path::absolute(directory).or_raise(failed)?;
    if let Ok(there) = path.canonicalize() {
        return Ok(there);
    }
    Ok(path)
}

/// One line of a factory: its name, its aliases, its directory, its repositories, its hub, and its default set and the
/// codes of its repositories when it has any.
fn line(factory: &Factory) -> String {
    let mut line = factory.name.to_string();
    if !factory.aliases.is_empty() {
        let aliases: Vec<String> = factory.aliases.iter().map(ToString::to_string).collect();
        line.push_str(&format!(" ({})", aliases.join(", ")));
    }
    if let Some(directory) = &factory.directory {
        line.push_str(&format!("  {}", directory.display()));
    }
    if !factory.repositories.is_empty() {
        let repositories: Vec<String> = factory
            .repositories
            .iter()
            .map(ToString::to_string)
            .collect();
        line.push_str(&format!("  {}", repositories.join(", ")));
    }
    line.push_str(&format!("  hub {}", factory.hub));
    if !factory.default_repositories.is_empty() {
        let default_set: Vec<String> = factory
            .default_repositories
            .iter()
            .map(ToString::to_string)
            .collect();
        line.push_str(&format!("  default {}", default_set.join(", ")));
    }
    if !factory.codes.is_empty() {
        let codes: Vec<String> = factory
            .codes
            .iter()
            .map(|(repository, code)| format!("{code}={repository}"))
            .collect();
        line.push_str(&format!("  codes {}", codes.join(", ")));
    }
    line
}

/// The operation that `args` ask for.
fn declaration(args: &FactoryAddArgs) -> Result<DeclareFactory, CmdError> {
    Ok(DeclareFactory {
        name: factory_name(&args.name)?,
        aliases: names(&args.aliases)?,
        repositories: repositories(&args.repositories)?,
        default_repositories: repositories(&args.default_repositories)?,
        codes: codes(&args.codes)?,
        hub: args
            .hub
            .as_deref()
            .map(|hub| {
                MachineName::new(hub)
                    .or_raise(|| CmdError::failed(format!("`{hub}` is no machine name")))
            })
            .transpose()?,
        directory: args.directory.as_deref().map(absolute).transpose()?,
    })
}

/// The operation that `args` ask for, which changes something.
fn change(args: &FactorySetArgs) -> Result<ChangeFactory, CmdError> {
    let aliases = if args.no_aliases {
        Some(Vec::new())
    } else if args.aliases.is_empty() {
        None
    } else {
        Some(names(&args.aliases)?)
    };
    let default_repositories = if args.no_default {
        Some(Vec::new())
    } else if args.default_repositories.is_empty() {
        None
    } else {
        Some(repositories(&args.default_repositories)?)
    };
    let repositories = if args.repositories.is_empty() {
        None
    } else {
        Some(repositories(&args.repositories)?)
    };
    let mut codes: BTreeMap<Repository, Option<RepositoryCode>> = codes(&args.codes)?
        .into_iter()
        .map(|(repository, code)| (repository, Some(code)))
        .collect();
    for named in self::repositories(&args.no_codes)? {
        let repository = named.repository();
        if codes.insert(repository.clone(), None).flatten().is_some() {
            bail!(CmdError::failed(format!(
                "`{repository}` is named by both --code and --no-code"
            )));
        }
    }
    let directory = args.directory.as_deref().map(absolute).transpose()?;
    if aliases.is_none()
        && repositories.is_none()
        && default_repositories.is_none()
        && codes.is_empty()
        && directory.is_none()
    {
        bail!(CmdError::failed(
            "Nothing to change: name --dir, --repo, --default, --no-default, --code, --no-code, --alias or --no-aliases"
        ));
    }
    Ok(ChangeFactory {
        factory: factory_name(&args.factory)?,
        aliases,
        repositories,
        default_repositories,
        codes,
        directory,
    })
}

/// Declare a factory.
pub async fn factory_add(args: FactoryAddArgs) -> Result<(), CmdError> {
    let declare = declaration(&args)?;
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

/// Change a factory's directory, repositories, default set, codes or aliases.
pub async fn factory_set(args: FactorySetArgs) -> Result<(), CmdError> {
    let change = change(&args)?;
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
        StreamError::Unanswered => silent(&socket),
        error => CmdError::failed(error.to_string()),
    })?;
    if directory.factories.is_empty() {
        println!("No factories. Declare one with `komrade factory add <name> --dir <path>`.");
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
        for text in [
            "git@github.com:cruxy-eu/komrade.git",
            "https://github.com/cruxy-eu/komrade",
            "github.com/cruxy-eu/komrade",
        ] {
            assert_eq!(repository(text).unwrap().to_string(), text);
        }
        assert!(repository("komrade").is_err());
        assert!(repository("../cruxy-eu/komrade").is_err());
        let refused = repository("https://tom:hunter2@github.com/komrade").unwrap_err();
        assert!(!format!("{refused:?}").contains("hunter2"));
    }

    /// What clap makes of `arguments`, as those of `T`.
    fn parsed<T: Args>(arguments: &[&str]) -> std::result::Result<T, clap::Error> {
        let command = T::augment_args(clap::Command::new("factory").no_binary_name(true));
        T::from_arg_matches(&command.try_get_matches_from(arguments)?)
    }

    fn named(texts: &[&str]) -> Vec<NamedRepository> {
        texts.iter().map(|text| text.parse().unwrap()).collect()
    }

    #[test]
    fn a_factory_is_declared_with_its_default_set() {
        let docs = "git@github.com:acme/docs.git";
        let platform = "github.com/acme/platform";
        let with = |arguments: &[&str]| declaration(&parsed(arguments).unwrap()).unwrap();

        let declared = with(&[
            "kp",
            "--repo",
            platform,
            "--default",
            docs,
            "--default",
            platform,
        ]);

        assert_eq!(declared.repositories, named(&[platform]));
        assert_eq!(declared.default_repositories, named(&[docs, platform]));
        assert_eq!(with(&["kp"]).default_repositories, []);
    }

    #[test]
    fn a_default_set_is_replaced_taken_away_or_left_alone() {
        let docs = "github.com/acme/docs";
        let default_set = |arguments: &[&str]| {
            let change = change(&parsed(arguments).unwrap()).unwrap();
            (change.default_repositories, change.repositories)
        };

        assert_eq!(
            default_set(&["kp", "--default", docs]),
            (Some(named(&[docs])), None)
        );
        assert_eq!(default_set(&["kp", "--no-default"]), (Some(vec![]), None));
        assert_eq!(
            default_set(&["kp", "--repo", docs]),
            (None, Some(named(&[docs])))
        );
        assert!(change(&parsed(&["kp"]).unwrap()).is_err());
        assert!(parsed::<FactorySetArgs>(&["kp", "--default", docs, "--no-default"]).is_err());
    }

    #[test]
    fn a_code_is_given_with_its_repository_replaced_and_taken_away() {
        let platform: Repository = "github.com/acme/platform".parse().unwrap();
        let docs: Repository = "github.com/acme/docs".parse().unwrap();
        let p = RepositoryCode::new("p").unwrap();
        let change = |arguments: &[&str]| change(&parsed(arguments).unwrap());

        let declared =
            declaration(&parsed(&["kp", "--code", "p=https://github.com/acme/platform"]).unwrap())
                .unwrap();
        let changed = change(&[
            "kp",
            "--code",
            "p=github.com/acme/platform",
            "--no-code",
            "github.com/acme/docs",
        ])
        .unwrap();

        assert_eq!(
            declared.codes,
            BTreeMap::from([(platform.clone(), p.clone())])
        );
        assert_eq!(declared.repositories, []);
        assert_eq!(
            changed.codes,
            BTreeMap::from([(platform, Some(p)), (docs, None)])
        );
        for refused in [
            &["kp", "--code", "p"][..],
            &["kp", "--code", "P=github.com/acme/platform"],
            &["kp", "--code", "p=platform"],
            &[
                "kp",
                "--code",
                "p=github.com/acme/platform",
                "--code",
                "q=git@github.com:acme/platform.git",
            ],
            &[
                "kp",
                "--code",
                "p=github.com/acme/platform",
                "--no-code",
                "github.com/acme/platform",
            ],
        ] {
            assert!(change(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn a_line_says_what_a_factory_has() {
        let bare = Factory {
            name: FactoryName::new("kp").unwrap(),
            aliases: vec![],
            repositories: vec![],
            default_repositories: vec![],
            codes: BTreeMap::new(),
            hub: MachineName::new("laptop").unwrap(),
            directory: None,
        };
        let whole = Factory {
            aliases: vec![FactoryName::new("platform").unwrap()],
            repositories: vec!["github.com/acme/platform".parse().unwrap()],
            directory: Some("/git/kp".into()),
            ..bare.clone()
        };

        let with_default_set = Factory {
            default_repositories: vec![
                "github.com/acme/docs".parse().unwrap(),
                "github.com/acme/platform".parse().unwrap(),
            ],
            ..bare.clone()
        };

        let with_codes = Factory {
            codes: codes(&[
                "p=github.com/acme/platform".to_owned(),
                "docs=git@github.com:acme/docs.git".to_owned(),
            ])
            .unwrap(),
            ..bare.clone()
        };

        assert_eq!(line(&bare), "kp  hub laptop");
        assert_eq!(
            line(&with_codes),
            "kp  hub laptop  codes docs=github.com/acme/docs, p=github.com/acme/platform"
        );
        assert_eq!(
            line(&with_default_set),
            "kp  hub laptop  default github.com/acme/docs, github.com/acme/platform"
        );
        assert_eq!(
            line(&whole),
            "kp (platform)  /git/kp  github.com/acme/platform  hub laptop"
        );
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
