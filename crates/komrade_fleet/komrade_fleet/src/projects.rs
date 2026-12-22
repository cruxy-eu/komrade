//! How the projects of a machine's configuration become factories, once, when a daemon first makes its directory.
//!
//! A project of `[projects.<name>]` names directories by patterns; a factory has one directory on a machine.
//! The edge hands in the part of each pattern before a `*`, as a [`ProjectFound`]. What becomes of it is decided
//! here: the project's name and aliases, if they are names of factories, the repository it names as its `repo`,
//! and its directory. The repositories of its clones are found in that directory later, as those of any factory.

use std::collections::BTreeSet;
use std::path::PathBuf;

use komrade_kernel::{FactoryName, FactoryNameError, Repository};

use crate::directory::DeclareFactoryError;
use crate::factory_dir::FactoryDir;

/// One project of the configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFound {
    /// The name of `[projects.<name>]`, as it is written.
    pub name: String,
    /// Its `aliases`, as they are written.
    pub aliases: Vec<String>,
    /// The repository it names as its `repo`, when it names one that is a repository.
    pub repository: Option<Repository>,
    /// The part before a `*` of each of its `paths`, in their order.
    pub directories: Vec<FactoryDir>,
}

/// A clone, or a worktree of one, that the edge found in the directory of a factory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FoundClone {
    /// Where it was found: what says whose it is.
    pub path: PathBuf,
    /// The repository that its `origin` names.
    pub repository: Repository,
}

/// Why a project, or a name of one, did not become part of a factory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LeftOut {
    /// The project's name is no name of a factory, so the project is left out.
    #[error("the project `{project}` is left out: {error}")]
    Name {
        project: String,
        error: FactoryNameError,
    },
    /// An alias is no name of a factory, so it is left out of the factory.
    #[error("the alias `{alias}` of the project `{project}` is left out: {error}")]
    Alias {
        project: String,
        alias: String,
        error: FactoryNameError,
    },
    /// An alias is the name of another project's factory, or an alias of a factory before it, so it is left out of
    /// this one.
    #[error(
        "the alias `{alias}` of the project `{project}` is left out: it is the factory `{factory}`'s"
    )]
    AliasTaken {
        project: String,
        alias: FactoryName,
        factory: FactoryName,
    },
    /// The project has another directory than the one its factory got, which is not below that one.
    #[error(
        "the directory `{directory}` of the project `{project}` is left out: a factory has one directory"
    )]
    Directory {
        project: String,
        directory: FactoryDir,
    },
    /// The directory of the project is the one of a factory before it, so its factory has none.
    #[error(
        "the directory `{directory}` of the project `{project}` is left out: it is the factory `{factory}`'s"
    )]
    DirectoryTaken {
        project: String,
        directory: FactoryDir,
        factory: FactoryName,
    },
    /// The project names no directory, so its factory has none.
    #[error("the factory of the project `{project}` has no directory: the project names none")]
    NoDirectory { project: String },
    /// The factory of the project could not be declared in the directory.
    #[error("the project `{project}` is left out: {error}")]
    NotDeclared {
        project: String,
        error: DeclareFactoryError,
    },
}

impl LeftOut {
    /// What to do about it, in a few words, for the log of the daemon: the projects become factories once.
    pub fn remedy(&self) -> String {
        match self {
            Self::Name { project, .. } => format!(
                "declare it under a name of lowercase letters, digits and `-` with `komrade factory add <name> --dir <path>`; `[projects.{project}]` is not read again"
            ),
            Self::Alias { project, .. } | Self::AliasTaken { project, .. } => format!(
                "add another alias to the factory of `{project}` with `komrade factory set {project} --alias <alias>`"
            ),
            Self::NotDeclared { project, .. } => format!(
                "declare `{project}` under a name of its own with `komrade factory add <name> --dir <path>`"
            ),
            Self::Directory { directory, .. } => format!(
                "declare a factory for it with `komrade factory add <name> --dir {directory}`"
            ),
            Self::DirectoryTaken { project, .. } | Self::NoDirectory { project } => format!(
                "give it a directory of its own with `komrade factory set {project} --dir <path>`"
            ),
        }
    }
}

/// What a factory of a project is: its name, its aliases, its repositories and its directory, before it has a hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryOfProject {
    pub name: FactoryName,
    pub aliases: BTreeSet<FactoryName>,
    pub repositories: BTreeSet<Repository>,
    pub directory: Option<FactoryDir>,
}

/// What the projects become: a factory for each project that can be one, and what was left out, and why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FromProjects {
    pub factories: Vec<FactoryOfProject>,
    pub left_out: Vec<LeftOut>,
}

/// The factory of each of `projects`, which does not depend on their order where names meet:
/// the name of a project that becomes a factory wins over an alias of another project, and an alias that two
/// projects have is the first one's. So is a directory that two projects have.
pub fn factories_of(projects: &[ProjectFound]) -> FromProjects {
    let mut from = FromProjects::default();
    let mut named = Vec::new();
    for project in projects {
        let name = match FactoryName::new(&project.name) {
            Ok(name) => name,
            Err(error) => {
                from.left_out.push(LeftOut::Name {
                    project: project.name.clone(),
                    error,
                });
                continue;
            }
        };
        named.push((project, name));
    }
    let names: BTreeSet<FactoryName> = named.iter().map(|(_, name)| name.clone()).collect();
    for (project, name) in named {
        let mut aliases = BTreeSet::new();
        for alias in &project.aliases {
            let alias = match FactoryName::new(alias) {
                Ok(alias) => alias,
                Err(error) => {
                    from.left_out.push(LeftOut::Alias {
                        project: project.name.clone(),
                        alias: alias.clone(),
                        error,
                    });
                    continue;
                }
            };
            if alias == name {
                continue;
            }
            let owner = names.get(&alias).or_else(|| owner(&from.factories, &alias));
            match owner {
                Some(owner) => from.left_out.push(LeftOut::AliasTaken {
                    project: project.name.clone(),
                    alias: alias.clone(),
                    factory: owner.clone(),
                }),
                None => {
                    aliases.insert(alias);
                }
            }
        }
        let directory = directory_of(project, &mut from);
        from.factories.push(FactoryOfProject {
            name,
            aliases,
            repositories: project.repository.iter().cloned().collect(),
            directory,
        });
    }
    from
}

/// The directory of the factory of `project`: its first one that is below no other of its own, unless a factory of
/// `from` has it. What is left out of its directories is said in `from`.
fn directory_of(project: &ProjectFound, from: &mut FromProjects) -> Option<FactoryDir> {
    let mut outermost: Vec<&FactoryDir> = Vec::new();
    for directory in &project.directories {
        let below_another = project
            .directories
            .iter()
            .any(|other| other != directory && other.holds(directory.as_path()));
        if !below_another && !outermost.contains(&directory) {
            outermost.push(directory);
        }
    }
    let project_name = || project.name.clone();
    let mut outermost = outermost.into_iter().cloned();
    let Some(directory) = outermost.next() else {
        from.left_out.push(LeftOut::NoDirectory {
            project: project_name(),
        });
        return None;
    };
    from.left_out
        .extend(outermost.map(|directory| LeftOut::Directory {
            project: project_name(),
            directory,
        }));
    let owner = from
        .factories
        .iter()
        .find(|factory| factory.directory.as_ref() == Some(&directory))
        .map(|factory| factory.name.clone());
    match owner {
        Some(factory) => {
            from.left_out.push(LeftOut::DirectoryTaken {
                project: project_name(),
                directory,
                factory,
            });
            None
        }
        None => Some(directory),
    }
}

/// The factory among `factories` that `name` is the name or an alias of.
fn owner<'a>(factories: &'a [FactoryOfProject], name: &FactoryName) -> Option<&'a FactoryName> {
    factories
        .iter()
        .find(|factory| &factory.name == name || factory.aliases.contains(name))
        .map(|factory| &factory.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(text: &str) -> Repository {
        text.parse().expect("a repository")
    }

    fn name(text: &str) -> FactoryName {
        FactoryName::new(text).expect("a factory name")
    }

    fn dir(text: &str) -> FactoryDir {
        FactoryDir::new(text).expect("a directory")
    }

    fn project(called: &str, aliases: &[&str], directories: &[&str]) -> ProjectFound {
        ProjectFound {
            name: called.to_owned(),
            aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
            repository: None,
            directories: directories.iter().copied().map(dir).collect(),
        }
    }

    #[test]
    fn a_project_becomes_a_factory_with_its_repo_and_its_directory() {
        let kp = ProjectFound {
            repository: Some(repository("github.com/acme/platform")),
            ..project("kp", &["platform"], &["/git/kp", "/git/kp"])
        };

        let from = factories_of(&[kp]);

        assert_eq!(
            from,
            FromProjects {
                factories: vec![FactoryOfProject {
                    name: name("kp"),
                    aliases: BTreeSet::from([name("platform")]),
                    repositories: BTreeSet::from([repository("github.com/acme/platform")]),
                    directory: Some(dir("/git/kp")),
                }],
                left_out: vec![],
            }
        );
    }

    #[test]
    fn a_factory_has_one_directory_and_what_is_left_out_of_a_project_is_said() {
        let projects = [
            project("api", &[], &["/git/work/api", "/git/work", "/srv/api"]),
            project("nowhere", &[], &[]),
            project("work", &[], &["/git/work"]),
        ];

        let from = factories_of(&projects);

        assert_eq!(
            from.factories
                .iter()
                .map(|factory| (&factory.name, factory.directory.clone()))
                .collect::<Vec<_>>(),
            [
                (&name("api"), Some(dir("/git/work"))),
                (&name("nowhere"), None),
                (&name("work"), None),
            ]
        );
        assert_eq!(
            from.left_out,
            [
                LeftOut::Directory {
                    project: "api".into(),
                    directory: dir("/srv/api"),
                },
                LeftOut::NoDirectory {
                    project: "nowhere".into(),
                },
                LeftOut::DirectoryTaken {
                    project: "work".into(),
                    directory: dir("/git/work"),
                    factory: name("api"),
                },
            ]
        );
    }

    #[test]
    fn a_name_that_is_no_name_of_a_factory_is_left_out_with_its_text_and_never_panics() {
        let long = "a".repeat(64);
        let projects = [
            project("cruxy.eu", &[], &["/c"]),
            project(&long, &[], &["/l"]),
            project("ok", &["with.dot", "", "UPPER"], &["/o"]),
        ];

        let from = factories_of(&projects);

        assert_eq!(
            from.factories
                .iter()
                .map(|factory| &factory.name)
                .collect::<Vec<_>>(),
            [&name("ok")]
        );
        assert!(from.factories[0].aliases.is_empty());
        let texts: Vec<(&str, Option<&str>)> = from
            .left_out
            .iter()
            .map(|left_out| match left_out {
                LeftOut::Name { project, .. } => (project.as_str(), None),
                LeftOut::Alias { project, alias, .. } => (project.as_str(), Some(alias.as_str())),
                other => panic!("no other case: {other:?}"),
            })
            .collect();
        assert_eq!(
            texts,
            [
                ("cruxy.eu", None),
                (long.as_str(), None),
                ("ok", Some("with.dot")),
                ("ok", Some("")),
                ("ok", Some("UPPER")),
            ]
        );
        assert!(
            from.left_out
                .iter()
                .all(|left_out| !left_out.remedy().is_empty())
        );
    }

    #[test]
    fn what_cannot_be_a_factory_is_left_out_and_said() {
        let projects = [
            project("komrade", &["kp", "Bad_Alias"], &["/k"]),
            project("Work", &[], &["/w"]),
            project("kp", &[], &["/kp"]),
            project("gmq", &["kp", "komrade"], &["/g"]),
        ];

        let from = factories_of(&projects);

        assert_eq!(
            from.factories
                .iter()
                .map(|factory| (&factory.name, &factory.aliases))
                .collect::<Vec<_>>(),
            [
                (&name("komrade"), &BTreeSet::new()),
                (&name("kp"), &BTreeSet::new()),
                (&name("gmq"), &BTreeSet::new()),
            ]
        );
        assert_eq!(
            from.left_out,
            [
                LeftOut::Name {
                    project: "Work".into(),
                    error: FactoryName::new("Work").expect_err("no name"),
                },
                LeftOut::AliasTaken {
                    project: "komrade".into(),
                    alias: name("kp"),
                    factory: name("kp"),
                },
                LeftOut::Alias {
                    project: "komrade".into(),
                    alias: "Bad_Alias".into(),
                    error: FactoryName::new("Bad_Alias").expect_err("no name"),
                },
                LeftOut::AliasTaken {
                    project: "gmq".into(),
                    alias: name("kp"),
                    factory: name("kp"),
                },
                LeftOut::AliasTaken {
                    project: "gmq".into(),
                    alias: name("komrade"),
                    factory: name("komrade"),
                },
            ]
        );
    }

    #[test]
    fn a_project_s_own_name_wins_over_another_s_alias_whatever_their_order() {
        let komrade = project("komrade", &["kp"], &["/k"]);
        let kp = project("kp", &[], &["/kp"]);

        let before = factories_of(&[komrade.clone(), kp.clone()]);
        let after = factories_of(&[kp, komrade]);

        for from in [&before, &after] {
            let mut factories: Vec<_> = from
                .factories
                .iter()
                .map(|factory| (factory.name.clone(), factory.aliases.clone()))
                .collect();
            factories.sort();
            assert_eq!(
                factories,
                [
                    (name("komrade"), BTreeSet::new()),
                    (name("kp"), BTreeSet::new())
                ]
            );
            assert_eq!(
                from.left_out,
                [LeftOut::AliasTaken {
                    project: "komrade".into(),
                    alias: name("kp"),
                    factory: name("kp"),
                }]
            );
        }
    }
}
