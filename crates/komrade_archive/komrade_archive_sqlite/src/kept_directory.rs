//! What the database keeps of the fleet directory, as a document of its own, and how it is read back.
//!
//! The directory is kept whole, as one JSON document, so saving it is one statement.
//! The document is this crate's own type: a change inside the fleet changes what is kept only where this module
//! says so. A directory is made again through its constructor, so a document cannot break one of its invariants.

use std::collections::{BTreeMap, BTreeSet};

use komrade_fleet::{
    Factory, FactoryError, FleetDirectory, Machine, Project, ProjectDir, ProjectDirError,
    ProjectError,
};
use komrade_kernel::{
    FactoryName, KomradeName, MachineName, NamedRepository, NamedRepositoryError, ProjectName,
    RepositoryCode, RepositoryCodeError,
};
use serde::{Deserialize, Serialize};

/// What is kept is no directory that this build reads, or the directory could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what is kept of the fleet directory is not what this build keeps of it: {reason}")]
pub(crate) struct KeptDirectoryError {
    reason: String,
}

/// The document of `directory`.
pub(crate) fn write(directory: &FleetDirectory) -> Result<String, KeptDirectoryError> {
    let document = KeptDirectory {
        this_machine: directory.this_machine().clone(),
        me: directory.me().cloned(),
        machines: directory
            .machines()
            .map(|machine| KeptMachine {
                name: machine.name().clone(),
                directories: machine
                    .directories()
                    .iter()
                    .map(|(project, directory)| (project.clone(), directory.to_string()))
                    .collect(),
            })
            .collect(),
        factories: directory
            .factories()
            .map(|factory| KeptFactory {
                name: factory.name().clone(),
                aliases: factory.aliases().clone(),
                hub: factory.hub().clone(),
            })
            .collect(),
        projects: directory
            .projects()
            .map(|project| KeptProject {
                name: project.name().clone(),
                factory: project.factory().clone(),
                aliases: project.aliases().clone(),
                repositories: project
                    .repositories()
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                default_repositories: project
                    .default_repositories()
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                codes: project
                    .codes()
                    .iter()
                    .map(|(repository, code)| (repository.to_string(), code.to_string()))
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_string(&document).map_err(|error| KeptDirectoryError {
        reason: error.to_string(),
    })
}

/// A part of `project` that was kept and that this build does not read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LeftOut {
    pub(crate) project: ProjectName,
    pub(crate) error: LeftOutError,
}

/// Why a part of a project is not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum LeftOutError {
    #[error("a repository: {error}")]
    Repository { error: NamedRepositoryError },
    #[error("the code of a repository: {error}")]
    Code { error: RepositoryCodeError },
}

/// The directory that `document` is, and the repositories and codes that are left out of it: one that cannot be
/// read does not take the fleet with it.
pub(crate) fn read(document: &str) -> Result<(FleetDirectory, Vec<LeftOut>), KeptDirectoryError> {
    let unreadable = |reason: String| KeptDirectoryError { reason };
    let document: KeptDirectory =
        serde_json::from_str(document).map_err(|error| unreadable(error.to_string()))?;
    let factories = document
        .factories
        .into_iter()
        .map(|kept| Factory::new(kept.name, kept.aliases, kept.hub))
        .collect::<Result<Vec<_>, FactoryError>>()
        .map_err(|error| unreadable(error.to_string()))?;
    let mut left_out = Vec::new();
    let projects = document
        .projects
        .into_iter()
        .map(|kept| {
            let mut readable = |texts: Vec<String>| {
                let mut repositories = Vec::<NamedRepository>::new();
                for text in texts {
                    match text.parse() {
                        Ok(repository) => repositories.push(repository),
                        Err(error) => left_out.push(LeftOut {
                            project: kept.name.clone(),
                            error: LeftOutError::Repository { error },
                        }),
                    }
                }
                repositories.into_iter().collect()
            };
            let repositories = readable(kept.repositories);
            let default_repositories = readable(kept.default_repositories);
            let mut codes = BTreeMap::new();
            for (text, code) in kept.codes {
                let coded = text
                    .parse::<NamedRepository>()
                    .map_err(|error| LeftOutError::Repository { error })
                    .and_then(|named| {
                        let code = RepositoryCode::new(&code)
                            .map_err(|error| LeftOutError::Code { error })?;
                        Ok((named.repository().clone(), code))
                    });
                match coded {
                    Ok((repository, code)) => {
                        codes.insert(repository, code);
                    }
                    Err(error) => left_out.push(LeftOut {
                        project: kept.name.clone(),
                        error,
                    }),
                }
            }
            let project = Project::new(kept.name, kept.aliases, repositories, kept.factory)?;
            Ok(project
                .with_default_repositories(default_repositories)
                .with_codes(codes))
        })
        .collect::<Result<Vec<_>, ProjectError>>()
        .map_err(|error| unreadable(error.to_string()))?;
    let machines = document
        .machines
        .into_iter()
        .map(|kept| {
            let directories = kept
                .directories
                .into_iter()
                .map(|(project, directory)| Ok((project, ProjectDir::new(&directory)?)))
                .collect::<Result<_, ProjectDirError>>()?;
            Ok(Machine::with_directories(kept.name, directories))
        })
        .collect::<Result<Vec<_>, ProjectDirError>>()
        .map_err(|error| unreadable(error.to_string()))?;
    let directory = FleetDirectory::restore(document.this_machine, machines, factories, projects)
        .map_err(|error| unreadable(error.to_string()))?;
    let directory = match document.me {
        Some(me) => directory.with_me(me),
        None => directory,
    };
    Ok((directory, left_out))
}

#[derive(Serialize, Deserialize)]
struct KeptDirectory {
    this_machine: MachineName,
    /// What I am called, and no such key in a directory from before it had that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    me: Option<KomradeName>,
    machines: Vec<KeptMachine>,
    factories: Vec<KeptFactory>,
    projects: Vec<KeptProject>,
}

#[derive(Serialize, Deserialize)]
struct KeptMachine {
    name: MachineName,
    /// The directory of each project on it, by the project's name.
    directories: BTreeMap<ProjectName, String>,
}

#[derive(Serialize, Deserialize)]
struct KeptFactory {
    name: FactoryName,
    aliases: BTreeSet<FactoryName>,
    hub: MachineName,
}

#[derive(Serialize, Deserialize)]
struct KeptProject {
    name: ProjectName,
    /// The factory it belongs to.
    factory: FactoryName,
    aliases: BTreeSet<ProjectName>,
    /// Each by the URL it was named by, or as `host/owner/name`.
    repositories: Vec<String>,
    /// Its default set, each written as those are, and no such key when it is every repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    default_repositories: Vec<String>,
    /// The code of each repository that has one, by `host/owner/name`, and no such key when none has.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    codes: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCUMENT: &str = r#"{"this_machine":"laptop","machines":[{"name":"laptop","directories":{"komrade":"/git/komrade"}}],"factories":[{"name":"acme","aliases":["ac"],"hub":"laptop"}],"projects":[{"name":"komrade","factory":"acme","aliases":["kp"],"repositories":["github.com/cruxy-eu/docs","git@github.com:cruxy-eu/komrade.git"]}]}"#;

    /// What the project of [`DOCUMENT`] ends with.
    const REPOSITORIES: &str =
        r#""repositories":["github.com/cruxy-eu/docs","git@github.com:cruxy-eu/komrade.git"]"#;

    /// [`DOCUMENT`] with `parts` after the repositories of its project.
    fn with(parts: &str) -> String {
        DOCUMENT.replace(REPOSITORIES, &format!("{REPOSITORIES},{parts}"))
    }

    fn directory() -> FleetDirectory {
        let laptop = MachineName::new("laptop").expect("a machine name");
        let acme = FactoryName::new("acme").expect("a name");
        let aliases = BTreeSet::from([FactoryName::new("ac").expect("a name")]);
        let mut directory = FleetDirectory::new(laptop.clone());
        directory
            .declare_factory(Factory::new(acme.clone(), aliases, laptop).expect("a factory"))
            .expect("declared");
        directory
            .declare(
                Project::new(
                    ProjectName::new("komrade").expect("a name"),
                    BTreeSet::from([ProjectName::new("kp").expect("a name")]),
                    [
                        "git@github.com:cruxy-eu/komrade.git",
                        "github.com/cruxy-eu/docs",
                    ]
                    .map(|text| text.parse::<NamedRepository>().expect("a repository"))
                    .into_iter()
                    .collect(),
                    acme,
                )
                .expect("a project"),
                Some(ProjectDir::new("/git/komrade").expect("a directory")),
            )
            .expect("declared");
        directory
    }

    #[test]
    fn the_document_of_a_directory_is_fixed() {
        assert_eq!(write(&directory()).expect("written"), DOCUMENT);
        assert_eq!(read(DOCUMENT).expect("read"), (directory(), vec![]));
    }

    #[test]
    fn my_name_is_kept_in_it() {
        let document = DOCUMENT.replace(
            r#""this_machine":"laptop","#,
            r#""this_machine":"laptop","me":"tom","#,
        );
        let directory = directory().with_me(KomradeName::new("tom").expect("a name"));

        assert_eq!(write(&directory).expect("written"), document);
        assert_eq!(read(&document).expect("read"), (directory, vec![]));
    }

    #[test]
    fn a_default_set_is_kept_as_it_was_named() {
        let document = with(r#""default_repositories":["git@github.com:cruxy-eu/komrade.git"]"#);

        let (directory, left_out) = read(&document).expect("read");

        let project = directory.projects().next().expect("a project");
        assert_eq!(
            project.default_repositories(),
            &["git@github.com:cruxy-eu/komrade.git"]
                .map(|text| text.parse::<NamedRepository>().expect("a repository"))
                .into_iter()
                .collect()
        );
        assert_eq!(left_out, []);
        assert_eq!(write(&directory).expect("written"), document);
    }

    #[test]
    fn the_codes_of_the_repositories_are_kept() {
        let document = with(r#""codes":{"github.com/cruxy-eu/komrade":"kr"}"#);
        let with_one_unreadable =
            document.replace(r#""codes":{"#, r#""codes":{"../acme/widgets":"w","#);

        let (directory, left_out) = read(&document).expect("read");

        let codes = directory.codes();
        assert_eq!(
            codes
                .iter()
                .map(|(repository, code)| (repository.to_string(), code.as_str()))
                .collect::<Vec<_>>(),
            [("github.com/cruxy-eu/komrade".to_owned(), "kr")]
        );
        assert_eq!(left_out, []);
        assert_eq!(write(&directory).expect("written"), document);
        let (read, left_out) = read(&with_one_unreadable).expect("read");
        assert_eq!(read, directory);
        assert_eq!(left_out.len(), 1);
    }

    #[test]
    fn a_code_that_is_none_any_more_is_left_out_alone() {
        let codes = |of: &str| with(&format!(r#""codes":{{{of}}}"#));
        let readable = r#""github.com/cruxy-eu/komrade":"kr""#;
        let refused = format!(r#""github.com/cruxy-eu/docs":"D_1",{readable}"#);

        let (directory, left_out) = read(&codes(&refused)).expect("read");

        assert_eq!(directory, read(&codes(readable)).expect("read").0);
        assert_eq!(
            left_out,
            [LeftOut {
                project: ProjectName::new("komrade").expect("a name"),
                error: LeftOutError::Code {
                    error: RepositoryCodeError::Invalid { name: "D_1".into() }
                },
            }]
        );
    }

    #[test]
    fn a_repository_that_is_none_any_more_is_left_out_of_its_project() {
        // An earlier build took the path `../acme/widgets` for a repository on the host `..`, and `@`, `?` and `#`
        // for a part of a name.
        let earlier = DOCUMENT.replace(
            r#""repositories":["#,
            r#""repositories":["../acme/widgets","example.com/acme/wid@gets","example.com/acme/widgets?a","example.com/acme/widgets#a","#,
        );

        let (read, left_out) = read(&earlier).expect("read");

        assert_eq!(read, directory());
        let reserved = NamedRepositoryError::Name {
            error: komrade_kernel::RepositoryError::Reserved,
        };
        let errors = [
            NamedRepositoryError::Url {
                error: komrade_kernel::RemoteUrlError::Local,
            },
            reserved.clone(),
            reserved.clone(),
            reserved,
        ];
        assert_eq!(
            left_out,
            errors.map(|error| LeftOut {
                project: ProjectName::new("komrade").expect("a name"),
                error: LeftOutError::Repository { error },
            })
        );
    }

    #[test]
    fn a_document_that_breaks_an_invariant_is_no_directory() {
        let hub_elsewhere = DOCUMENT.replace(r#""hub":"laptop""#, r#""hub":"minipc""#);

        let factory_unknown = DOCUMENT.replace(r#""factory":"acme""#, r#""factory":"home""#);
        let relative = DOCUMENT.replace("/git/komrade", "git/komrade");

        assert!(read(&hub_elsewhere).is_err());
        assert!(read(&factory_unknown).is_err());
        assert!(read(&relative).is_err());
        assert!(read("not a document").is_err());
    }
}
