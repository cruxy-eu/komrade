//! The projects of the machine's configuration, with the clones in their directories: what the fleet turns into
//! factories on a daemon's first start.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_fleet::{FoundClone, ProjectFound};
use komrade_kernel::Repository;
use komrade_machine::Config;
use komrade_machine::workspace::WorkspaceCache;
use komrade_tmux::{TmuxContext, TmuxPtyBackend};

use crate::checkouts::repository_of;

/// Each project of `config`'s `[projects]`, by name, with every clone that has a worktree in its directories and
/// an `origin` that names a repository.
///
/// It searches the directories of the projects as the overview does, and reads the `origin` of each clone, so it
/// blocks: call it off the runtime's own threads. It changes nothing on disk.
pub fn projects_found(config: &Config) -> Vec<ProjectFound> {
    let cache = WorkspaceCache::new(config);
    cache.refresh_worktrees(None::<&TmuxPtyBackend<TmuxContext>>, &[]);
    let workspace = cache.workspace(Vec::new());
    let mut git_directories: BTreeMap<&str, BTreeSet<PathBuf>> = BTreeMap::new();
    for group in &workspace.groups {
        let found = git_directories
            .entry(group.dir.project.as_str())
            .or_default();
        found.extend(
            group
                .worktrees
                .iter()
                .filter_map(|worktree| worktree.repository.clone()),
        );
    }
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
            clones: git_directories
                .get(name.as_str())
                .into_iter()
                .flatten()
                .filter_map(|git_directory| {
                    Some(FoundClone {
                        repository: repository_of(git_directory)?,
                        path: clone_of(git_directory),
                    })
                })
                .collect(),
        })
        .collect()
}

/// The clone whose git directory is `git_directory`: the directory that holds it as `.git`, or itself when it is
/// the git directory of a bare clone.
fn clone_of(git_directory: &Path) -> PathBuf {
    match git_directory.file_name() {
        Some(name) if name == ".git" => git_directory
            .parent()
            .map_or_else(|| git_directory.to_path_buf(), Path::to_path_buf),
        _ => git_directory.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use komrade_machine::config::{ProjectConfig, ProjectsConfig};

    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .expect("git runs");
        assert!(status.success(), "git {args:?} failed");
    }

    /// A clone at `dir` with one commit, whose `origin` is `origin` when there is one.
    fn clone_at(dir: &Path, origin: Option<&str>) {
        fs::create_dir_all(dir).expect("a directory");
        git(dir, &["init", "--quiet", "--initial-branch", "main"]);
        git(
            dir,
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--quiet",
                "--allow-empty",
                "--message",
                "initial",
            ],
        );
        if let Some(origin) = origin {
            git(dir, &["remote", "add", "origin", origin]);
        }
    }

    #[test]
    fn a_project_is_found_with_the_clones_in_its_directories_that_name_a_repository() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let root = tmp.path().canonicalize().expect("a path");
        clone_at(&root.join("work/api"), Some("git@github.com:acme/api.git"));
        clone_at(&root.join("work/scratch"), None);
        let config = Config {
            projects: ProjectsConfig(BTreeMap::from([(
                "work".to_string(),
                ProjectConfig {
                    paths: vec![root.join("work").to_string_lossy().into_owned()],
                    aliases: vec!["w".into()],
                    repo: None,
                },
            )])),
            ..Config::default()
        };

        let found = projects_found(&config);

        assert_eq!(
            found,
            [ProjectFound {
                name: "work".into(),
                aliases: vec!["w".into()],
                repository: None,
                clones: vec![FoundClone {
                    path: root.join("work/api"),
                    repository: "github.com/acme/api".parse().expect("a repository"),
                }],
            }]
        );
    }

    #[test]
    fn a_clone_is_the_directory_of_its_git_directory_unless_it_is_bare() {
        assert_eq!(
            clone_of(Path::new("/git/komrade/main/.git")),
            Path::new("/git/komrade/main")
        );
        assert_eq!(
            clone_of(Path::new("/git/komrade/.bare")),
            Path::new("/git/komrade/.bare")
        );
    }
}
