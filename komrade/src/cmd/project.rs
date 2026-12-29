//! `komrade project`: the projects declared in the fleet directory.
//!
//! Every command asks the local daemon, through the feature `fleet` of its control plane.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::Args;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_fleet_client::{
    ChangeProject, DeclareProject, Directory, FleetClient, NamedRepository, Project, ProjectName,
    RemoveProject, Repository, RepositoryCode,
};
use komrade_machine::prelude::*;

use crate::cmd::CmdError;
use crate::cmd::factory::factory_name;
use crate::local_daemon::{daemon_socket, no_daemon, silent, unanswered};

/// Arguments every `komrade project` command takes.
#[derive(Args)]
pub struct ProjectArgs {
    /// The daemon's Unix socket [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,
}

/// Arguments for `komrade project add`.
#[derive(Args)]
pub struct ProjectAddArgs {
    /// What to call the project, as `komrade`
    pub name: String,

    /// The factory it belongs to, by its name or an alias [default: the only one there is]
    #[arg(long)]
    pub factory: Option<String>,

    /// Its directory on this machine, made when it is not there. Everything below it is the project's
    /// [default: a directory of its name below `workspaces_root` in `[daemon]`]
    #[arg(long = "dir")]
    pub directory: Option<PathBuf>,

    /// A repository it works on, by the URL of a remote or as `github.com/owner/name`, next to those of the clones
    /// in its directory
    #[arg(long = "repo")]
    pub repositories: Vec<String>,

    /// A repository that a new workspace takes when none is named, written as for --repo. It is the project's too
    /// [default: every repository of the project]
    #[arg(long = "default")]
    pub default_repositories: Vec<String>,

    /// The code of a repository, as `kp=github.com/owner/name`, with which a pull request of it is shown as `kp#13`:
    /// a lowercase letter, then lowercase letters, digits and `-`, at most 16. No other repository of the fleet has it
    #[arg(long = "code", value_name = "CODE=REPO")]
    pub codes: Vec<String>,

    /// Another name that finds it
    #[arg(long = "alias")]
    pub aliases: Vec<String>,

    #[command(flatten)]
    pub daemon: ProjectArgs,
}

/// Arguments for `komrade project set`.
#[derive(Args)]
pub struct ProjectSetArgs {
    /// The project, by its name or an alias
    pub project: String,

    /// The factory it goes to, by its name or an alias. It has the same hub as the one it leaves
    #[arg(long)]
    pub factory: Option<String>,

    /// Its directory on this machine, made when it is not there. The one it had stays on disk
    #[arg(long = "dir")]
    pub directory: Option<PathBuf>,

    /// The repositories that are named for it, in place of the ones that were. Those that --default named stay
    #[arg(long = "repo")]
    pub repositories: Vec<String>,

    /// The repositories that a new workspace takes when none is named, in place of the ones it took. They are the
    /// project's too
    #[arg(long = "default", conflicts_with = "no_default")]
    pub default_repositories: Vec<String>,

    /// Have a new workspace take every repository of the project again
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
    pub daemon: ProjectArgs,
}

/// Arguments for `komrade project rm`.
#[derive(Args)]
pub struct ProjectRmArgs {
    /// The project, by its name or an alias
    pub project: String,

    #[command(flatten)]
    pub daemon: ProjectArgs,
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

fn project_name(text: &str) -> Result<ProjectName, CmdError> {
    ProjectName::new(text).or_raise(|| CmdError::failed(format!("`{text}` is no project name")))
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

fn names(texts: &[String]) -> Result<Vec<ProjectName>, CmdError> {
    texts.iter().map(|text| project_name(text)).collect()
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

/// One line of a project: its name, its aliases, its directory, its repositories, and its default set and the codes
/// of its repositories when it has any.
pub(super) fn line(project: &Project) -> String {
    let mut line = project.name.to_string();
    if !project.aliases.is_empty() {
        let aliases: Vec<String> = project.aliases.iter().map(ToString::to_string).collect();
        line.push_str(&format!(" ({})", aliases.join(", ")));
    }
    if let Some(directory) = &project.directory {
        line.push_str(&format!("  {}", directory.display()));
    }
    if !project.repositories.is_empty() {
        let repositories: Vec<String> = project
            .repositories
            .iter()
            .map(ToString::to_string)
            .collect();
        line.push_str(&format!("  {}", repositories.join(", ")));
    }
    if !project.default_repositories.is_empty() {
        let default_set: Vec<String> = project
            .default_repositories
            .iter()
            .map(ToString::to_string)
            .collect();
        line.push_str(&format!("  default {}", default_set.join(", ")));
    }
    if !project.codes.is_empty() {
        let codes: Vec<String> = project
            .codes
            .iter()
            .map(|(repository, code)| format!("{code}={repository}"))
            .collect();
        line.push_str(&format!("  codes {}", codes.join(", ")));
    }
    line
}

/// The project of `fleet` whose directory `here` is in, with that directory.
pub fn project_around<'a>(here: &Path, fleet: &'a Directory) -> Option<(&'a Path, &'a Project)> {
    let projects = fleet.projects.iter();
    projects
        .filter_map(|it| Some((it.directory.as_deref()?, it)))
        .filter(|(directory, _)| here.starts_with(directory))
        .max_by_key(|(directory, _)| directory.components().count())
}

/// The projects of `directory`, each under its factory. A factory with none is left out.
fn list(directory: &Directory) -> Vec<String> {
    let mut lines = Vec::new();
    for factory in &directory.factories {
        let projects: Vec<String> = directory
            .projects_of(&factory.name)
            .map(|project| format!("  {}", line(project)))
            .collect();
        if !projects.is_empty() {
            lines.push(factory.name.to_string());
            lines.extend(projects);
        }
    }
    lines
}

/// What is said when there is no project in `directory`: how I declare one, and a factory for it when there is none.
fn none_yet(directory: &Directory) -> &'static str {
    match directory.factories.as_slice() {
        [] => {
            "No projects, and no factory for one. Declare a factory with `komrade factory add <name>`, and then a \
             project with `komrade project add <name> --dir <path>`."
        }
        _ => "No projects. Declare one with `komrade project add <name> --dir <path>`.",
    }
}

/// The operation that `args` ask for.
fn declaration(args: &ProjectAddArgs) -> Result<DeclareProject, CmdError> {
    Ok(DeclareProject {
        name: project_name(&args.name)?,
        factory: args.factory.as_deref().map(factory_name).transpose()?,
        aliases: names(&args.aliases)?,
        repositories: repositories(&args.repositories)?,
        default_repositories: repositories(&args.default_repositories)?,
        codes: codes(&args.codes)?,
        directory: args.directory.as_deref().map(absolute).transpose()?,
    })
}

/// The operation that `args` ask for, which changes something.
fn change(args: &ProjectSetArgs) -> Result<ChangeProject, CmdError> {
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
    let factory = args.factory.as_deref().map(factory_name).transpose()?;
    if aliases.is_none()
        && factory.is_none()
        && repositories.is_none()
        && default_repositories.is_none()
        && codes.is_empty()
        && directory.is_none()
    {
        bail!(CmdError::failed(
            "Nothing to change: name --factory, --dir, --repo, --default, --no-default, --code, --no-code, --alias or --no-aliases"
        ));
    }
    Ok(ChangeProject {
        project: project_name(&args.project)?,
        factory,
        aliases,
        repositories,
        default_repositories,
        codes,
        directory,
    })
}

/// Declare a project.
pub async fn project_add(args: ProjectAddArgs) -> Result<(), CmdError> {
    let declare = declaration(&args)?;
    let (fleet, socket) = fleet(args.daemon.socket)?;
    let declared = fleet
        .declare_project(declare)
        .await
        .map_err(|error| unsent(&socket, &error))?;
    match declared {
        Ok(project) => println!("Declared {}  factory {}", line(&project), project.factory),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Change a project's factory, directory, repositories, default set, codes or aliases.
pub async fn project_set(args: ProjectSetArgs) -> Result<(), CmdError> {
    let change = change(&args)?;
    let (fleet, socket) = fleet(args.daemon.socket)?;
    let changed = fleet
        .change_project(change)
        .await
        .map_err(|error| unsent(&socket, &error))?;
    match changed {
        Ok(project) => println!("Changed {}  factory {}", line(&project), project.factory),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Print the projects of the fleet, under their factories.
pub async fn project_list(args: ProjectArgs) -> Result<(), CmdError> {
    let (fleet, socket) = fleet(args.socket)?;
    let directory = fleet.directory().await.map_err(|error| match error {
        StreamError::Unreachable => no_daemon(&socket),
        StreamError::Unanswered => silent(&socket),
        error => CmdError::failed(error.to_string()),
    })?;
    if directory.projects.is_empty() {
        println!("{}", none_yet(&directory));
        return Ok(());
    }
    for line in list(&directory) {
        println!("{line}");
    }
    Ok(())
}

/// Remove a project.
pub async fn project_rm(args: ProjectRmArgs) -> Result<(), CmdError> {
    let remove = RemoveProject {
        project: project_name(&args.project)?,
    };
    let (fleet, socket) = fleet(args.daemon.socket)?;
    let removed = fleet
        .remove_project(remove)
        .await
        .map_err(|error| unsent(&socket, &error))?;
    match removed {
        Ok(project) => println!("Removed {}", project.name),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use komrade_fleet_client::{Factory, Mesh};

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
        let command = T::augment_args(clap::Command::new("project").no_binary_name(true));
        T::from_arg_matches(&command.try_get_matches_from(arguments)?)
    }

    fn named(texts: &[&str]) -> Vec<NamedRepository> {
        texts.iter().map(|text| text.parse().unwrap()).collect()
    }

    #[test]
    fn a_project_is_declared_with_its_default_set() {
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
        assert!(parsed::<ProjectSetArgs>(&["kp", "--default", docs, "--no-default"]).is_err());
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
    fn a_line_says_what_a_project_has() {
        let bare = Project {
            name: ProjectName::new("kp").unwrap(),
            factory: "acme".parse().unwrap(),
            aliases: vec![],
            repositories: vec![],
            default_repositories: vec![],
            codes: BTreeMap::new(),
            directory: None,
        };
        let whole = Project {
            aliases: vec![ProjectName::new("platform").unwrap()],
            repositories: vec!["github.com/acme/platform".parse().unwrap()],
            directory: Some("/git/kp".into()),
            ..bare.clone()
        };

        let with_default_set = Project {
            default_repositories: vec![
                "github.com/acme/docs".parse().unwrap(),
                "github.com/acme/platform".parse().unwrap(),
            ],
            ..bare.clone()
        };

        let with_codes = Project {
            codes: codes(&[
                "p=github.com/acme/platform".to_owned(),
                "docs=git@github.com:acme/docs.git".to_owned(),
            ])
            .unwrap(),
            ..bare.clone()
        };

        assert_eq!(line(&bare), "kp");
        assert_eq!(
            line(&with_codes),
            "kp  codes docs=github.com/acme/docs, p=github.com/acme/platform"
        );
        assert_eq!(
            line(&with_default_set),
            "kp  default github.com/acme/docs, github.com/acme/platform"
        );
        assert_eq!(
            line(&whole),
            "kp (platform)  /git/kp  github.com/acme/platform"
        );
    }

    #[test]
    fn projects_are_listed_under_their_factories() {
        let project = |name: &str, factory: &str| Project {
            name: name.parse().unwrap(),
            factory: factory.parse().unwrap(),
            aliases: vec![],
            repositories: vec![],
            default_repositories: vec![],
            codes: BTreeMap::new(),
            directory: None,
        };
        let factory = |name: &str| Factory {
            name: name.parse().unwrap(),
            aliases: vec![],
            hub: "laptop".parse().unwrap(),
        };
        let directory = Directory {
            this_machine: "laptop".parse().unwrap(),
            me: "tom".parse().unwrap(),
            machines: vec![],
            factories: vec![factory("acme"), factory("empty"), factory("home")],
            projects: vec![
                project("gadgets", "acme"),
                project("notes", "home"),
                project("platform", "acme"),
            ],
            mesh: Mesh::Local,
        };

        assert_eq!(
            list(&directory),
            ["acme", "  gadgets", "  platform", "home", "  notes"]
        );
    }

    #[test]
    fn a_project_is_declared_in_a_factory_and_goes_to_another() {
        let declared = |arguments: &[&str]| declaration(&parsed(arguments).unwrap()).unwrap();
        let acme = Some("acme".parse().unwrap());

        assert_eq!(declared(&["kp"]).factory, None);
        assert_eq!(declared(&["kp", "--factory", "acme"]).factory, acme);
        let moved = change(&parsed(&["kp", "--factory", "acme"]).unwrap()).unwrap();
        assert_eq!(moved.factory, acme);
    }

    #[tokio::test]
    async fn fails_clearly_when_no_daemon_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");

        let err = project_list(ProjectArgs {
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
