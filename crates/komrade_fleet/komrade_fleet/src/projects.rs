//! How the projects of a machine's configuration become factories, once, when a daemon first makes its directory.
//!
//! A project of `[projects.<name>]` names directories; a factory names repositories.
//! The edge finds the clones in a project's directories and reads the repository that each one's `origin` names,
//! and hands that in as a [`ProjectFound`]. What becomes of it is decided here: the project's name and aliases, if
//! they are names of factories, and the repositories of its clones, with the one it names as its `repo`.
//!
//! The clones themselves, with their paths, are what a machine learns of the clones it has
//! (step A4 of the plan): this module hands them on and keeps none of them.

use std::collections::BTreeSet;
use std::path::PathBuf;

use komrade_kernel::{FactoryName, FactoryNameError, Repository};

use crate::directory::DeclareFactoryError;

/// One project of the configuration, with what the edge found in its directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFound {
    /// The name of `[projects.<name>]`, as it is written.
    pub name: String,
    /// Its `aliases`, as they are written.
    pub aliases: Vec<String>,
    /// The repository it names as its `repo`, when it names one that is a repository.
    pub repository: Option<Repository>,
    /// Every clone in its directories, of which `origin` names a repository.
    pub clones: Vec<FoundClone>,
}

/// A clone that the edge found in the directories of a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FoundClone {
    /// Its directory: the main checkout, or the git directory of a bare clone.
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
    /// No clone in the project's directories has an `origin` that names a repository, and it names no `repo`.
    #[error("the project `{project}` is left out: no clone in its directories names a repository")]
    NoRepository { project: String },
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
                "declare it under a name of lowercase letters, digits and `-` with `komrade factory add <name> --repo <url>`; `[projects.{project}]` is not read again"
            ),
            Self::Alias { project, .. } | Self::AliasTaken { project, .. } => format!(
                "add another alias to the factory of `{project}` with `komrade factory set {project} --alias <alias>`"
            ),
            Self::NotDeclared { project, .. } => format!(
                "declare `{project}` under a name of its own with `komrade factory add <name> --repo <url>`"
            ),
            Self::NoRepository { project } => format!(
                "declare it with `komrade factory add {project} --repo <url>`; `[projects.{project}]` is not read again"
            ),
        }
    }
}

/// What a factory of a project is: its name, its aliases and its repositories, before it has a hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryOfProject {
    pub name: FactoryName,
    pub aliases: BTreeSet<FactoryName>,
    pub repositories: BTreeSet<Repository>,
}

/// What the projects become: a factory for each project that can be one, and what was left out, and why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FromProjects {
    pub factories: Vec<FactoryOfProject>,
    pub left_out: Vec<LeftOut>,
}

/// The factory of each of `projects`, which does not depend on their order where names meet:
/// the name of a project that becomes a factory wins over an alias of another project, and an alias that two
/// projects have is the first one's.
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
        let repositories: BTreeSet<Repository> = project
            .clones
            .iter()
            .map(|clone| clone.repository.clone())
            .chain(project.repository.clone())
            .collect();
        if repositories.is_empty() {
            from.left_out.push(LeftOut::NoRepository {
                project: project.name.clone(),
            });
            continue;
        }
        named.push((project, name, repositories));
    }
    let names: BTreeSet<FactoryName> = named.iter().map(|(_, name, _)| name.clone()).collect();
    for (project, name, repositories) in named {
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
        from.factories.push(FactoryOfProject {
            name,
            aliases,
            repositories,
        });
    }
    from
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

    fn clone(path: &str, repository_text: &str) -> FoundClone {
        FoundClone {
            path: PathBuf::from(path),
            repository: repository(repository_text),
        }
    }

    fn project(called: &str, aliases: &[&str], clones: Vec<FoundClone>) -> ProjectFound {
        ProjectFound {
            name: called.to_owned(),
            aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
            repository: None,
            clones,
        }
    }

    #[test]
    fn a_project_becomes_a_factory_of_the_repositories_of_its_clones() {
        let work = project(
            "work",
            &["w"],
            vec![
                clone("/git/work/api", "github.com/acme/api"),
                clone("/git/work/web", "github.com/acme/web"),
                clone("/git/work/api-2", "github.com/acme/api"),
            ],
        );

        let from = factories_of(&[work]);

        assert_eq!(
            from,
            FromProjects {
                factories: vec![FactoryOfProject {
                    name: name("work"),
                    aliases: BTreeSet::from([name("w")]),
                    repositories: BTreeSet::from([
                        repository("github.com/acme/api"),
                        repository("github.com/acme/web")
                    ]),
                }],
                left_out: vec![],
            }
        );
    }

    #[test]
    fn the_repo_of_a_project_is_one_of_its_repositories_also_with_no_clone() {
        let gmq = ProjectFound {
            repository: Some(repository("github.com/cruxy/gaslightmq")),
            ..project("gmq", &[], vec![])
        };

        let from = factories_of(&[gmq]);

        assert_eq!(
            from.factories[0].repositories,
            BTreeSet::from([repository("github.com/cruxy/gaslightmq")])
        );
    }

    #[test]
    fn a_name_that_is_no_name_of_a_factory_is_left_out_with_its_text_and_never_panics() {
        let long = "a".repeat(64);
        let projects = [
            project(
                "cruxy.eu",
                &[],
                vec![clone("/c", "github.com/cruxy-eu/komrade")],
            ),
            project(&long, &[], vec![clone("/l", "github.com/acme/long")]),
            project(
                "ok",
                &["with.dot", "", "UPPER"],
                vec![clone("/o", "github.com/acme/ok")],
            ),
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
            project(
                "komrade",
                &["kp", "Bad_Alias"],
                vec![clone("/k", "github.com/cruxy-eu/komrade")],
            ),
            project("Work", &[], vec![clone("/w", "github.com/acme/api")]),
            project("kp", &[], vec![clone("/kp", "github.com/acme/kp")]),
            project(
                "gmq",
                &["kp", "komrade"],
                vec![clone("/g", "github.com/cruxy/gaslightmq")],
            ),
            project("empty", &[], vec![]),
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
                LeftOut::NoRepository {
                    project: "empty".into(),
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
        let komrade = project(
            "komrade",
            &["kp"],
            vec![clone("/k", "github.com/cruxy-eu/komrade")],
        );
        let kp = project("kp", &[], vec![clone("/kp", "github.com/acme/kp")]);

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
