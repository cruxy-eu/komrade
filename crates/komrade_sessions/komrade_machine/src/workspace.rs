//! The projects of `[projects]`: their names, their directories, and what is called after them.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use globset::Glob;
use komrade_git::GitRepoUrl;
use komrade_pty::PtyName;

use crate::config::ProjectsConfig;
use crate::worktree::expand_path;

/// The name I chose for a project: the `<name>` of `[projects.<name>]`.
/// It is what a project is known by, so it is also what points at one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConfiguredProjectName(String);

impl ConfiguredProjectName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A project, as it is configured under `[projects.<name>]`: its name and
/// the other names it is found by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredProject {
    pub name: ConfiguredProjectName,
    pub aliases: Vec<String>,
}

impl ConfiguredProject {
    /// `projects`, each under its own name.
    pub fn by_name(
        projects: impl IntoIterator<Item = ConfiguredProject>,
    ) -> BTreeMap<ConfiguredProjectName, ConfiguredProject> {
        projects
            .into_iter()
            .map(|project| (project.name.clone(), project))
            .collect()
    }
}

/// A directory that one of a project's `paths` matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredProjectDir {
    /// The project whose pattern matched it.
    pub project: ConfiguredProjectName,
    pub path: PathBuf,
    /// What a `*` of that pattern matched: `komrade` for `~/git/cruxy/*`,
    /// and nothing for a pattern without a `*`.
    pub below: PathBuf,
}

/// A short name for a project's repository, such as `kp` in `kp#12`: the
/// project's name or one of its aliases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoCode {
    pub code: String,
    pub repo: GitRepoUrl,
}

impl ConfiguredProjectDir {
    /// The deepest of `dirs` containing `path`, other than `path` itself.
    pub fn containing<'a>(
        dirs: &'a [ConfiguredProjectDir],
        path: &Path,
    ) -> Option<&'a ConfiguredProjectDir> {
        dirs.iter()
            .filter(|dir| path != dir.path && path.starts_with(&dir.path))
            .max_by_key(|dir| dir.path.components().count())
    }

    /// What this directory is called: its project's name, followed by what
    /// a `*` matched, if any: `gmq`, `cruxy/komrade`.
    pub fn name(&self) -> String {
        self.called(self.project.as_str())
    }

    /// What `path`, inside this directory, is called: the directory's name
    /// followed by the path below it, such as `gmq/main`.
    pub fn name_of(&self, path: &Path) -> String {
        match path.strip_prefix(&self.path) {
            Ok(below) if below.as_os_str().is_empty() => self.name(),
            Ok(below) => format!("{}/{}", self.name(), below.display()),
            Err(_) => path.display().to_string(),
        }
    }

    /// This directory under `name`, its project's name or one of its
    /// aliases: `cx/komrade`.
    pub fn called(&self, name: &str) -> String {
        if self.below.as_os_str().is_empty() {
            name.to_string()
        } else {
            format!("{name}/{}", self.below.display())
        }
    }
}

impl ProjectsConfig {
    /// The projects, each under its name.
    pub fn projects(&self) -> BTreeMap<ConfiguredProjectName, ConfiguredProject> {
        ConfiguredProject::by_name(self.0.iter().map(|(name, project)| ConfiguredProject {
            name: ConfiguredProjectName::new(name),
            aliases: project.aliases.clone(),
        }))
    }

    /// Every directory a project's paths match, sorted, each listed once:
    /// it is a directory of the project with the most specific pattern
    /// matching it, the one whose part before any `*` is the longest.
    pub fn dirs(&self) -> Vec<ConfiguredProjectDir> {
        let mut found: BTreeMap<PathBuf, (usize, ConfiguredProjectDir)> = BTreeMap::new();
        for (name, project) in &self.0 {
            for pattern in &project.paths {
                let (base, matches) = Self::matching_dirs(pattern);
                let specificity = base.components().count();
                for path in matches {
                    let dir = ConfiguredProjectDir {
                        project: ConfiguredProjectName::new(name),
                        below: path.strip_prefix(&base).unwrap_or(Path::new("")).into(),
                        path: path.clone(),
                    };
                    if found
                        .get(&path)
                        .is_none_or(|(known, _)| specificity > *known)
                    {
                        found.insert(path, (specificity, dir));
                    }
                }
            }
        }
        found.into_values().map(|(_, dir)| dir).collect()
    }

    /// The codes of the projects that are one repository: the name and
    /// every alias of each. The longest code comes first, so a reader
    /// matching them in order finds `kannika-platform` before `kannika`.
    pub fn codes(&self) -> Vec<RepoCode> {
        let mut codes: Vec<RepoCode> = self
            .0
            .iter()
            .filter_map(|(name, project)| project.repo.as_ref().map(|repo| (name, project, repo)))
            .flat_map(|(name, project, repo)| {
                std::iter::once(name)
                    .chain(&project.aliases)
                    .map(|code| RepoCode {
                        code: code.clone(),
                        repo: repo.clone(),
                    })
            })
            .collect();
        codes.sort_by(|a, b| {
            b.code
                .len()
                .cmp(&a.code.len())
                .then_with(|| a.code.cmp(&b.code))
        });
        codes
    }

    /// What `path` is called in the project containing it, such as
    /// `gmq/main`, or `None` when no project contains it.
    pub fn name_of(&self, path: &Path) -> Option<String> {
        let dirs = self.dirs();
        ConfiguredProjectDir::containing(&dirs, path).map(|dir| dir.name_of(path))
    }

    /// The part of `pattern` before any `*`, and the directories it
    /// matches. `*` matches within one directory level and never a hidden
    /// directory. Symlinked directories are not followed.
    fn matching_dirs(pattern: &str) -> (PathBuf, Vec<PathBuf>) {
        let mut dirs = vec![PathBuf::new()];
        for component in expand_path(pattern, Path::new("/")).components() {
            let name = match component {
                Component::Normal(name) => name.to_string_lossy().into_owned(),
                other => {
                    for dir in &mut dirs {
                        dir.push(other);
                    }
                    continue;
                }
            };
            if !name.contains('*') {
                for dir in &mut dirs {
                    dir.push(&name);
                }
                continue;
            }
            let Ok(glob) = Glob::new(&name) else {
                return (PathBuf::new(), Vec::new());
            };
            let matcher = glob.compile_matcher();
            dirs = dirs
                .iter()
                .flat_map(|dir| child_dirs(dir))
                .filter(|child| {
                    child.file_name().is_some_and(|child_name| {
                        !child_name.to_string_lossy().starts_with('.')
                            && matcher.is_match(child_name)
                    })
                })
                .collect();
        }
        let base = pattern_base(pattern);
        let base = base.canonicalize().unwrap_or(base);
        let dirs = dirs
            .into_iter()
            .filter(|dir| dir.is_dir())
            .filter_map(|dir| dir.canonicalize().ok())
            .collect();
        (base, dirs)
    }
}

/// The part of `pattern`, a path of a project, before the first directory with a `*` in its name.
pub fn pattern_base(pattern: &str) -> PathBuf {
    expand_path(pattern, Path::new("/"))
        .components()
        .take_while(|component| !component.as_os_str().to_string_lossy().contains('*'))
        .collect()
}

pub fn child_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect()
}

/// The names a new shell in the directory at `path` can get, shortest
/// first: `main`, `komrade/main`, up to its `name` in its project or,
/// outside every project, its path below `home`. `.` and `:` are
/// special in a tmux target, so they become `_`.
pub(crate) fn shell_names(home: Option<&Path>, path: &Path, name: Option<&str>) -> Vec<PtyName> {
    let sanitized = |part: &str| part.replace(['.', ':'], "_");
    let parts: Vec<String> = match name {
        Some(name) => name
            .split('/')
            .filter(|part| !part.is_empty())
            .map(sanitized)
            .collect(),
        None => home
            .and_then(|home| path.strip_prefix(home).ok())
            .unwrap_or(path)
            .components()
            .filter_map(|part| match part {
                Component::Normal(name) => Some(sanitized(&name.to_string_lossy())),
                _ => None,
            })
            .collect(),
    };
    (1..=parts.len())
        .map(|taken| PtyName::new(parts[parts.len() - taken..].join("/")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProjectConfig;
    use std::fs;

    fn projects(projects: &[(&str, Vec<String>, &[&str])]) -> ProjectsConfig {
        ProjectsConfig(
            projects
                .iter()
                .map(|(name, paths, aliases)| {
                    let project = ProjectConfig {
                        paths: paths.clone(),
                        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
                        repo: None,
                    };
                    (name.to_string(), project)
                })
                .collect(),
        )
    }

    #[test]
    fn codes_are_the_names_and_aliases_of_projects_that_are_one_repository() {
        let repo = |url: &str| GitRepoUrl::try_from(url.to_string()).unwrap();
        let kannika_platform = repo("https://github.com/cymo-eu/kannika-platform");
        let kannika = repo("https://github.com/cymo-eu/kannika");
        let project = |repo: Option<&GitRepoUrl>, aliases: &[&str]| ProjectConfig {
            paths: Vec::new(),
            aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
            repo: repo.cloned(),
        };
        let config = ProjectsConfig(BTreeMap::from([
            (
                "kp".to_string(),
                project(Some(&kannika_platform), &["kannika-platform"]),
            ),
            ("kannika".to_string(), project(Some(&kannika), &[])),
            ("tomverelst".to_string(), project(None, &["tv"])),
        ]));

        let code = |code: &str, repo: &GitRepoUrl| RepoCode {
            code: code.to_string(),
            repo: repo.clone(),
        };
        assert_eq!(
            config.codes(),
            vec![
                code("kannika-platform", &kannika_platform),
                code("kannika", &kannika),
                code("kp", &kannika_platform),
            ]
        );
    }

    fn project(name: &str, aliases: &[&str]) -> ConfiguredProject {
        ConfiguredProject {
            name: ConfiguredProjectName::new(name),
            aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        }
    }

    /// The directory at `path` of the project `project`, where a `*`
    /// matched `below`.
    fn dir(project: &str, path: PathBuf, below: &str) -> ConfiguredProjectDir {
        ConfiguredProjectDir {
            project: ConfiguredProjectName::new(project),
            path,
            below: PathBuf::from(below),
        }
    }

    fn pattern(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_star_matches_one_directory_level_and_no_hidden_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("kp/0.19/main")).unwrap();
        fs::create_dir_all(root.join("kp/0.20")).unwrap();
        fs::create_dir_all(root.join("kp/.bare")).unwrap();
        fs::write(root.join("kp/notes.md"), "").unwrap();

        let config = projects(&[(
            "kp",
            vec![pattern(&root.join("kp/*")), pattern(&root.join("kp/0.*"))],
            &[],
        )]);

        assert_eq!(
            config.dirs(),
            vec![
                dir("kp", root.join("kp/0.19"), "0.19"),
                dir("kp", root.join("kp/0.20"), "0.20")
            ]
        );
        let names: Vec<String> = config
            .dirs()
            .iter()
            .map(ConfiguredProjectDir::name)
            .collect();
        assert_eq!(names, ["kp/0.19", "kp/0.20"]);
    }

    #[test]
    fn the_base_of_a_pattern_is_what_is_before_the_first_star() {
        assert_eq!(pattern_base("/git/kp"), Path::new("/git/kp"));
        assert_eq!(pattern_base("/git/kp/*"), Path::new("/git/kp"));
        assert_eq!(pattern_base("/git/k*/0.19/*"), Path::new("/git"));
    }

    #[test]
    fn a_pattern_without_a_match_finds_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let config = projects(&[("gone", vec![pattern(&tmp.path().join("gone/*"))], &[])]);

        assert!(config.dirs().is_empty());
    }

    #[test]
    fn a_new_shell_is_named_after_as_few_directories_as_tell_it_apart() {
        let home = Path::new("/home/tom");
        let names = |path: &str| -> Vec<String> {
            shell_names(Some(home), Path::new(path), None)
                .iter()
                .map(PtyName::to_string)
                .collect()
        };

        assert_eq!(
            names("/home/tom/git/kp/0.19/main"),
            ["main", "0_19/main", "kp/0_19/main", "git/kp/0_19/main"]
        );
        assert_eq!(names("/srv/my.app"), ["my_app", "srv/my_app"]);
    }

    #[test]
    fn a_new_shell_in_a_project_is_named_after_the_project_instead_of_the_path() {
        let names = shell_names(
            Some(Path::new("/home/tom")),
            Path::new("/home/tom/git/cruxy/gaslightmq/0.1/main"),
            Some("gmq/0.1/main"),
        );

        assert_eq!(
            names.iter().map(PtyName::to_string).collect::<Vec<_>>(),
            ["main", "0_1/main", "gmq/0_1/main"]
        );
    }

    #[test]
    fn a_star_match_is_named_below_the_project_and_the_most_specific_name_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("cruxy/komrade")).unwrap();
        fs::create_dir_all(root.join("cruxy/gaslightmq")).unwrap();
        let config = projects(&[
            ("cruxy", vec![pattern(&root.join("cruxy/*"))], &["cx"]),
            (
                "gmq",
                vec![pattern(&root.join("cruxy/gaslightmq"))],
                &["gaslight"],
            ),
        ]);

        let dirs = config.dirs();
        assert_eq!(
            dirs,
            vec![
                dir("gmq", root.join("cruxy/gaslightmq"), ""),
                dir("cruxy", root.join("cruxy/komrade"), "komrade"),
            ]
        );
        let names: Vec<String> = dirs.iter().map(ConfiguredProjectDir::name).collect();
        assert_eq!(names, ["gmq", "cruxy/komrade"]);
        assert_eq!(dirs[1].called("cx"), "cx/komrade");
        assert_eq!(
            config.name_of(&root.join("cruxy/gaslightmq/main")),
            Some("gmq/main".to_string())
        );
        assert_eq!(config.name_of(&root.join("elsewhere/main")), None);
    }

    #[test]
    fn a_project_owns_its_aliases() {
        let config = projects(&[("cruxy", Vec::new(), &["cx"]), ("gmq", Vec::new(), &[])]);

        assert_eq!(
            config.projects(),
            ConfiguredProject::by_name([project("cruxy", &["cx"]), project("gmq", &[])])
        );
    }
}
