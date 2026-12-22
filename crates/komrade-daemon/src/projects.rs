//! The projects of the machine's configuration: what the fleet turns into factories on a daemon's first start.

use std::path::Path;

use komrade_fleet::{FactoryDir, ProjectFound};
use komrade_kernel::Repository;
use komrade_machine::Config;
use komrade_machine::workspace::pattern_base;

/// Each project of `config`'s `[projects]`, by name, with the part of each of its paths before a `*`.
///
/// It follows the symbolic links in those, so it reads the disk: call it off the runtime's own threads.
/// It changes nothing there.
pub fn projects_found(config: &Config) -> Vec<ProjectFound> {
    config
        .projects
        .0
        .iter()
        .map(|(name, project)| ProjectFound {
            name: name.clone(),
            aliases: project.aliases.clone(),
            repository: project
                .repo
                .as_ref()
                .and_then(|repo| Repository::from_remote_url(repo.as_str()).ok()),
            directories: project
                .paths
                .iter()
                .filter_map(|pattern| directory(name, &pattern_base(pattern)))
                .collect(),
        })
        .collect()
}

/// The directory at `path` as this machine knows it, also when it is not there yet.
fn directory(project: &str, path: &Path) -> Option<FactoryDir> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    FactoryDir::new(&path.to_string_lossy())
        .inspect_err(|error| {
            tracing::warn!(project, %error, "a path of a project is no directory of a factory");
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use komrade_machine::config::{ProjectConfig, ProjectsConfig};

    use super::*;

    #[test]
    fn a_project_is_found_with_the_part_of_its_paths_before_a_star() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let root = tmp.path().canonicalize().expect("a path");
        let text = |path: &str| root.join(path).to_string_lossy().into_owned();
        let config = Config {
            projects: ProjectsConfig(BTreeMap::from([(
                "work".to_string(),
                ProjectConfig {
                    paths: vec![text("work"), text("work/*"), text("later")],
                    aliases: vec!["w".into()],
                    repo: None,
                },
            )])),
            ..Config::default()
        };
        let dir = |path: &str| FactoryDir::new(&text(path)).expect("a directory");

        assert_eq!(
            projects_found(&config),
            [ProjectFound {
                name: "work".into(),
                aliases: vec!["w".into()],
                repository: None,
                directories: vec![dir("work"), dir("work"), dir("later")],
            }]
        );
    }
}
