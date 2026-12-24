//! The machine's worktrees across repositories: found in the configured
//! workspace groups and kept in a cache, so readers never wait on the scan.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::RwLock;

use globset::Glob;
use komrade_git::{GitBackend, GitRepoUrl, GitoxideBackend};
use komrade_pty::{PtyBackend, PtyName, SpawnError};
use komrade_tmux::TmuxSession;

use crate::config::{Config, ProjectsConfig};
use crate::worktree::expand_path;

/// The name I chose for a project: the `<name>` of `[projects.<name>]`.
/// It is what a project is known by, so it is also what points at one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectName(String);

impl ProjectName {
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
pub struct Project {
    pub name: ProjectName,
    pub aliases: Vec<String>,
}

impl Project {
    /// `projects`, each under its own name.
    pub fn by_name(projects: impl IntoIterator<Item = Project>) -> BTreeMap<ProjectName, Project> {
        projects
            .into_iter()
            .map(|project| (project.name.clone(), project))
            .collect()
    }
}

/// A directory that one of a project's `paths` matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDir {
    /// The project whose pattern matched it.
    pub project: ProjectName,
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

impl ProjectDir {
    /// The deepest of `dirs` containing `path`, other than `path` itself.
    pub fn containing<'a>(dirs: &'a [ProjectDir], path: &Path) -> Option<&'a ProjectDir> {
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
    pub fn projects(&self) -> BTreeMap<ProjectName, Project> {
        Project::by_name(self.0.iter().map(|(name, project)| Project {
            name: ProjectName::new(name),
            aliases: project.aliases.clone(),
        }))
    }

    /// Every directory a project's paths match, sorted, each listed once:
    /// it is a directory of the project with the most specific pattern
    /// matching it, the one whose part before any `*` is the longest.
    pub fn dirs(&self) -> Vec<ProjectDir> {
        let mut found: BTreeMap<PathBuf, (usize, ProjectDir)> = BTreeMap::new();
        for (name, project) in &self.0 {
            for pattern in &project.paths {
                let (base, matches) = Self::matching_dirs(pattern);
                let specificity = base.components().count();
                for path in matches {
                    let dir = ProjectDir {
                        project: ProjectName::new(name),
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
        ProjectDir::containing(&dirs, path).map(|dir| dir.name_of(path))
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

/// A worktree of the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceWorktree {
    pub path: PathBuf,
    /// `None` when HEAD is detached or unborn, or the worktree is gone.
    pub branch: Option<String>,
    /// Whether the shell opened for this worktree runs: a tmux session
    /// named after its directory.
    pub shell_live: bool,
    /// `None` until the build directories have been measured.
    pub build_dirs: Option<BuildDirs>,
    /// The git directory of its repository, shared by all the repository's
    /// worktrees. `None` when no refresh has found the worktree.
    pub repository: Option<PathBuf>,
}

impl WorkspaceWorktree {
    /// The shell of the worktree at `path`: the tmux session that belongs
    /// to it, started when there is none. `name` is what the worktree is
    /// called in its project, such as `gmq/main`, when one contains it.
    pub fn open_shell<B: PtyBackend>(
        backend: &B,
        path: &Path,
        name: Option<&str>,
    ) -> exn::Result<B::Pty, SpawnError> {
        if let Ok(shell) = backend.connect_at(path) {
            return Ok(shell);
        }
        backend.spawn_shell(&Self::free_pty_name(backend, path, name), path)
    }

    /// What a new tmux session for the worktree at `path` is called: after
    /// its directory, or after as many of the directories above it as it
    /// takes for no other session to be called the same. In a project,
    /// those above it are the project's name instead.
    ///
    /// The name is only what the session is listed as. Which worktree it
    /// belongs to, it says itself.
    fn free_pty_name<B: PtyBackend>(backend: &B, path: &Path, name: Option<&str>) -> PtyName {
        let mut names = Self::pty_names(dirs::home_dir().as_deref(), path, name);
        let longest = names.pop().unwrap_or_else(|| PtyName::new("komrade"));
        names
            .into_iter()
            .find(|name| backend.connect(name).is_err())
            .unwrap_or_else(|| {
                let taken = backend
                    .alive()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|pty| (crate::terminals::terminal_name(&pty.name), pty.directory))
                    .collect();
                let free = crate::terminals::terminal_name(&longest).free_among(&taken);
                crate::terminals::pty_name(&free)
            })
    }

    /// The names a session for the worktree at `path` can get, shortest
    /// first: `main`, `komrade/main`, up to its `name` in its project or,
    /// outside every project, its path below `home`. `.` and `:` are
    /// special in a tmux target, so they become `_`.
    pub(crate) fn pty_names(home: Option<&Path>, path: &Path, name: Option<&str>) -> Vec<PtyName> {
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
}

/// Cleaning a worktree's build directories failed.
#[derive(Debug, thiserror::Error)]
pub enum CleanBuildDirsError {
    #[error("{path} is not a git worktree: {reason}")]
    NotAWorktree { path: PathBuf, reason: String },
    #[error("failed to delete a build directory: {0}")]
    Delete(std::io::Error),
}

/// One build directory of a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildDir {
    /// Relative to the worktree, e.g. `api/target`.
    pub path: PathBuf,
    pub bytes: u64,
}

/// What cleaning the build directories of a worktree did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanedBuildDirs {
    /// The bytes freed.
    pub bytes: u64,
    /// Those that stay, relative to the worktree: another repository or
    /// worktree is in them, or may be, as they could not be searched whole.
    pub kept: Vec<PathBuf>,
}

/// The build directories of a worktree, sorted by path.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildDirs(Vec<BuildDir>);

impl BuildDirs {
    const NAMES: [&str; 2] = ["target", "node_modules"];

    pub fn new(mut dirs: Vec<BuildDir>) -> Self {
        dirs.sort_by(|a, b| a.path.cmp(&b.path));
        Self(dirs)
    }

    pub fn iter(&self) -> impl Iterator<Item = &BuildDir> {
        self.0.iter()
    }

    /// The disk all of them take together.
    pub fn bytes(&self) -> u64 {
        self.0.iter().map(|dir| dir.bytes).sum()
    }

    /// Delete these build directories of `worktree`, but those that may
    /// hold a repository by now. One already gone counts as freed.
    pub fn remove(&self, worktree: &Path) -> std::io::Result<CleanedBuildDirs> {
        let mut cleaned = CleanedBuildDirs::default();
        for dir in &self.0 {
            let path = worktree.join(&dir.path);
            if Self::bytes_without_repository(&path).is_none() {
                cleaned.kept.push(dir.path.clone());
                continue;
            }
            match std::fs::remove_dir_all(path) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
            cleaned.bytes += dir.bytes;
        }
        Ok(cleaned)
    }

    /// Find and measure the build directories of `worktree`: every
    /// `target/` and `node_modules/` that git ignores, at any depth outside
    /// nested repositories. One that holds a repository or a worktree, or
    /// that cannot be searched whole, is left out. Slow on large trees.
    pub fn measure<G: GitBackend>(worktree: &Path, git: &G) -> Self {
        Self::measured_and_kept(worktree, git).0
    }

    /// The build directories that can go, and those that stay.
    fn measured_and_kept<G: GitBackend>(worktree: &Path, git: &G) -> (Self, Vec<PathBuf>) {
        let candidates = Self::candidates(worktree);
        let ignored = git.ignored(worktree, &candidates).unwrap_or_default();
        let (mut measured, mut kept) = (Vec::new(), Vec::new());
        for path in ignored {
            match Self::bytes_without_repository(&worktree.join(&path)) {
                Some(bytes) => measured.push(BuildDir { path, bytes }),
                None => kept.push(path),
            }
        }
        (Self::new(measured), kept)
    }

    /// Find the build directories of `worktree` and delete those that hold
    /// no other repository or worktree.
    pub fn clean(
        worktree: &Path,
        git_options: HashMap<String, String>,
    ) -> Result<CleanedBuildDirs, CleanBuildDirsError> {
        let git =
            GitoxideBackend::open(Some(&worktree.to_path_buf()), git_options).map_err(|err| {
                CleanBuildDirsError::NotAWorktree {
                    path: worktree.to_path_buf(),
                    reason: err.to_string(),
                }
            })?;
        let (measured, kept) = Self::measured_and_kept(worktree, &git);
        let mut cleaned = measured
            .remove(worktree)
            .map_err(CleanBuildDirsError::Delete)?;
        cleaned.kept.extend(kept);
        cleaned.kept.sort();
        Ok(cleaned)
    }

    /// Every directory named like a build directory, relative to
    /// `worktree`. A match is not searched further, and neither is `.git`
    /// or a directory holding its own `.git`.
    fn candidates(worktree: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut pending = vec![PathBuf::new()];
        while let Some(relative) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(worktree.join(&relative)) else {
                continue;
            };
            for entry in entries.flatten() {
                if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    continue;
                }
                let name = entry.file_name();
                let path = relative.join(&name);
                if Self::NAMES.iter().any(|build_name| name == *build_name) {
                    found.push(path);
                } else if name != ".git" && !entry.path().join(".git").exists() {
                    pending.push(path);
                }
            }
        }
        found.sort();
        found
    }

    /// The disk that `dir` takes, or nothing when a repository or a worktree
    /// is in it, or may be: it cannot be searched whole.
    fn bytes_without_repository(dir: &Path) -> Option<u64> {
        // A build may be at work there.
        let is_gone = |err: &std::io::Error| err.kind() == std::io::ErrorKind::NotFound;
        let mut total = 0;
        let mut pending = vec![dir.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) if is_gone(&err) => continue,
                Err(_) => return None,
            };
            let mut of_a_bare_one = 0;
            for entry in entries {
                let entry = entry.ok()?;
                let name = entry.file_name();
                if name == ".git" {
                    return None;
                }
                of_a_bare_one += usize::from(name == "HEAD" || name == "objects" || name == "refs");
                match entry.metadata() {
                    Ok(metadata) if metadata.is_dir() => pending.push(entry.path()),
                    Ok(metadata) => total += metadata.len(),
                    Err(err) if is_gone(&err) => {}
                    Err(_) => return None,
                }
            }
            if of_a_bare_one == 3 {
                return None;
            }
        }
        Some(total)
    }
}

/// The worktrees in one directory of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeGroup {
    pub dir: ProjectDir,
    /// Sorted by path, never empty.
    pub worktrees: Vec<WorkspaceWorktree>,
}

/// The machine's worktrees, each listed once.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workspace {
    /// The configured projects, each under its name.
    pub projects: BTreeMap<ProjectName, Project>,
    /// The worktrees that are in a project, by its directory. Sorted by
    /// path.
    pub groups: Vec<WorktreeGroup>,
    /// The worktrees in no project, sorted by path.
    pub ungrouped: Vec<WorkspaceWorktree>,
}

impl Workspace {
    /// What `dir` is called under each alias of its project, such as
    /// `cx/komrade`.
    pub fn aliases_of(&self, dir: &ProjectDir) -> Vec<String> {
        self.projects
            .get(&dir.project)
            .into_iter()
            .flat_map(|project| &project.aliases)
            .map(|alias| dir.called(alias))
            .collect()
    }

    /// The tmux sessions among `all` that are not komrade's: neither a
    /// komrade session, named in `session_names`, nor the shell that
    /// belongs to one of this workspace's worktrees.
    pub fn other_tmux_sessions(
        &self,
        all: Vec<TmuxSession>,
        session_names: &[PtyName],
    ) -> Vec<TmuxSession> {
        let shell_names: Vec<String> = self
            .groups
            .iter()
            .flat_map(|group| &group.worktrees)
            .chain(&self.ungrouped)
            .filter_map(|worktree| TmuxSession::of(&all, &worktree.path))
            .map(|shell| shell.name.clone())
            .collect();
        all.into_iter()
            .filter(|session| {
                !session_names
                    .iter()
                    .map(PtyName::as_str)
                    .chain(shell_names.iter().map(String::as_str))
                    .any(|name| name == session.name)
            })
            .collect()
    }

    /// Put every worktree in the deepest of `project_dirs` containing it.
    /// Project directories without worktrees are left out.
    fn arrange(
        projects: BTreeMap<ProjectName, Project>,
        project_dirs: &[ProjectDir],
        mut worktrees: Vec<WorkspaceWorktree>,
    ) -> Self {
        worktrees.sort_by(|a, b| a.path.cmp(&b.path));
        let mut grouped: BTreeMap<&PathBuf, (&ProjectDir, Vec<WorkspaceWorktree>)> =
            BTreeMap::new();
        let mut ungrouped = Vec::new();
        for worktree in worktrees {
            match ProjectDir::containing(project_dirs, &worktree.path) {
                Some(dir) => grouped
                    .entry(&dir.path)
                    .or_insert_with(|| (dir, Vec::new()))
                    .1
                    .push(worktree),
                None => ungrouped.push(worktree),
            }
        }
        Self {
            projects,
            groups: grouped
                .into_values()
                .map(|(dir, worktrees)| WorktreeGroup {
                    dir: dir.clone(),
                    worktrees,
                })
                .collect(),
            ungrouped,
        }
    }
}

/// What searching a repository tells about one of its worktrees.
struct FoundWorktree {
    branch: Option<String>,
    repository: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct WorkspaceScan {
    project_dirs: Vec<ProjectDir>,
    worktrees: Vec<WorkspaceWorktree>,
}

/// The last known worktrees of the workspace. Reading never touches the
/// disk; the `refresh_*` methods do, and are meant for a background task.
pub struct WorkspaceCache {
    config: ProjectsConfig,
    git_options: HashMap<String, String>,
    scan: RwLock<WorkspaceScan>,
}

impl WorkspaceCache {
    /// An empty cache over `config`'s projects.
    pub fn new(config: &Config) -> Self {
        Self {
            config: config.projects.clone(),
            git_options: config.git.options.clone(),
            scan: RwLock::new(WorkspaceScan::default()),
        }
    }

    /// The workspace as of the last refresh, with each of `unscanned`
    /// added unless the refresh found a worktree at its path.
    pub fn workspace(&self, unscanned: Vec<WorkspaceWorktree>) -> Workspace {
        let scan = self.scan.read().unwrap().clone();
        let mut worktrees = scan.worktrees;
        for worktree in unscanned {
            if !worktrees.iter().any(|known| known.path == worktree.path) {
                worktrees.push(worktree);
            }
        }
        Workspace::arrange(self.config.projects(), &scan.project_dirs, worktrees)
    }

    /// Search the projects again, and the repositories at `also`, and re-read
    /// each worktree's branch and shell liveness, keeping the build
    /// directories already measured. Returns whether anything changed.
    pub fn refresh_worktrees<P: PtyBackend>(&self, pty: Option<&P>, also: &[PathBuf]) -> bool {
        let known: HashMap<PathBuf, Option<BuildDirs>> = self
            .scan
            .read()
            .unwrap()
            .worktrees
            .iter()
            .map(|worktree| (worktree.path.clone(), worktree.build_dirs.clone()))
            .collect();

        let mut found = BTreeMap::new();
        let mut project_dirs = Vec::new();
        for dir in self.config.dirs() {
            self.find_worktrees(&dir.path, &mut found);
            if found.contains_key(&dir.path) {
                continue;
            }
            for child in child_dirs(&dir.path) {
                self.find_worktrees(&child, &mut found);
            }
            project_dirs.push(dir);
        }
        for path in also {
            if let Ok(path) = path.canonicalize() {
                self.find_worktrees(&path, &mut found);
            }
        }

        let worktrees = found
            .into_iter()
            .map(|(path, found)| {
                let mut worktree = WorkspaceWorktree {
                    branch: found.branch,
                    build_dirs: known.get(&path).cloned().flatten(),
                    repository: Some(found.repository),
                    shell_live: false,
                    path,
                };
                worktree.shell_live =
                    pty.is_some_and(|backend| backend.connect_at(&worktree.path).is_ok());
                worktree
            })
            .collect();
        self.replace(|scan| {
            *scan = WorkspaceScan {
                project_dirs,
                worktrees,
            }
        })
    }

    /// Measure the build directories of every cached worktree. Returns
    /// whether anything changed.
    pub fn refresh_build_dirs(&self) -> bool {
        let paths: Vec<PathBuf> = self
            .scan
            .read()
            .unwrap()
            .worktrees
            .iter()
            .map(|worktree| worktree.path.clone())
            .collect();
        self.refresh_build_dirs_of(&paths)
    }

    /// Measure the build directories of the cached worktrees among
    /// `paths`. Returns whether anything changed.
    pub fn refresh_build_dirs_of(&self, paths: &[PathBuf]) -> bool {
        let measured: HashMap<PathBuf, BuildDirs> = paths
            .iter()
            .filter_map(|path| path.canonicalize().ok())
            .filter_map(|path| {
                let git = GitoxideBackend::open(Some(&path), self.git_options.clone()).ok()?;
                let build_dirs = BuildDirs::measure(&path, &git);
                Some((path, build_dirs))
            })
            .collect();
        self.replace(|scan| {
            for worktree in scan.worktrees.iter_mut() {
                if let Some(build_dirs) = measured.get(&worktree.path) {
                    worktree.build_dirs = Some(build_dirs.clone());
                }
            }
        })
    }

    /// Add every worktree of the repository at `dir` to `found`, with its
    /// branch. Does nothing when `dir` is already found or holds no `.git`.
    fn find_worktrees(&self, dir: &Path, found: &mut BTreeMap<PathBuf, FoundWorktree>) {
        if found.contains_key(dir) || !dir.join(".git").exists() {
            return;
        }
        let Ok(git) = GitoxideBackend::open(Some(&dir.to_path_buf()), self.git_options.clone())
        else {
            return;
        };
        let Ok(worktrees) = git.list_worktrees() else {
            return;
        };
        let Ok(repository) = git.common_dir() else {
            return;
        };
        for worktree in worktrees {
            if worktree.path.is_dir() {
                found.insert(
                    worktree.path,
                    FoundWorktree {
                        branch: worktree.branch,
                        repository: repository.clone(),
                    },
                );
            }
        }
    }

    fn replace(&self, update: impl FnOnce(&mut WorkspaceScan)) -> bool {
        let mut scan = self.scan.write().unwrap();
        let before = scan.clone();
        update(&mut scan);
        *scan != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProjectConfig;
    use komrade_git::MockGitBackend;
    use komrade_pty::MockPtyBackend;
    use komrade_pty::Pty;
    use std::fs;
    use std::process::Command;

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

    /// A cache over one project, `code`, with `paths`.
    fn cache(paths: Vec<String>) -> WorkspaceCache {
        WorkspaceCache::new(&Config {
            projects: projects(&[("code", paths, &[])]),
            ..Config::default()
        })
    }

    fn project(name: &str, aliases: &[&str]) -> Project {
        Project {
            name: ProjectName::new(name),
            aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        }
    }

    /// The directory at `path` of the project `project`, where a `*`
    /// matched `below`.
    fn dir(project: &str, path: PathBuf, below: &str) -> ProjectDir {
        ProjectDir {
            project: ProjectName::new(project),
            path,
            below: PathBuf::from(below),
        }
    }

    fn pattern(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .args(["--quiet"])
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }

    fn repo(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "--initial-branch", "main"]);
        git(
            dir,
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--allow-empty",
                "--message",
                "initial",
            ],
        );
    }

    fn linked_worktree(repo: &Path, dir: &Path, branch: &str) {
        fs::create_dir_all(dir.parent().unwrap()).unwrap();
        git(
            repo,
            &["worktree", "add", "-b", branch, &dir.to_string_lossy()],
        );
    }

    fn worktree(path: PathBuf, branch: &str) -> WorkspaceWorktree {
        WorkspaceWorktree {
            path,
            branch: Some(branch.to_string()),
            shell_live: false,
            build_dirs: None,
            repository: None,
        }
    }

    /// `workspace` without the repositories, which sit in temporary
    /// directories.
    fn plain(mut workspace: Workspace) -> Workspace {
        let grouped = workspace.groups.iter_mut().flat_map(|g| &mut g.worktrees);
        for worktree in grouped.chain(&mut workspace.ungrouped) {
            worktree.repository = None;
        }
        workspace
    }

    fn refreshed(cache: &WorkspaceCache) -> Workspace {
        cache.refresh_worktrees(None::<&MockPtyBackend>, &[]);
        plain(cache.workspace(Vec::new()))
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
        let names: Vec<String> = config.dirs().iter().map(ProjectDir::name).collect();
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
    fn a_group_holds_the_worktrees_directly_inside_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        repo(&root.join("clones/alpha"));
        repo(&root.join("clones/beta"));
        fs::create_dir_all(root.join("clones/plain")).unwrap();

        let workspace = refreshed(&cache(vec![pattern(&root.join("clones"))]));

        assert_eq!(
            workspace,
            Workspace {
                projects: Project::by_name([project("code", &[])]),
                groups: vec![WorktreeGroup {
                    dir: dir("code", root.join("clones"), ""),
                    worktrees: vec![
                        worktree(root.join("clones/alpha"), "main"),
                        worktree(root.join("clones/beta"), "main"),
                    ],
                }],
                ungrouped: Vec::new(),
            }
        );
    }

    #[test]
    fn a_new_directory_matching_the_pattern_becomes_a_group() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        repo(&root.join("kp/main"));
        linked_worktree(&root.join("kp/main"), &root.join("kp/0.19/fix"), "fix");
        let cache = cache(vec![pattern(&root.join("kp")), pattern(&root.join("kp/*"))]);

        let before = refreshed(&cache);
        assert_eq!(
            before.groups,
            vec![
                WorktreeGroup {
                    dir: dir("code", root.join("kp"), ""),
                    worktrees: vec![worktree(root.join("kp/main"), "main")],
                },
                WorktreeGroup {
                    dir: dir("code", root.join("kp/0.19"), "0.19"),
                    worktrees: vec![worktree(root.join("kp/0.19/fix"), "fix")],
                },
            ]
        );

        linked_worktree(&root.join("kp/main"), &root.join("kp/0.20/feat"), "feat");
        let after = refreshed(&cache);
        assert_eq!(
            after.groups[2],
            WorktreeGroup {
                dir: dir("code", root.join("kp/0.20"), "0.20"),
                worktrees: vec![worktree(root.join("kp/0.20/feat"), "feat")],
            }
        );
    }

    #[test]
    fn a_match_that_is_a_worktree_is_not_a_group() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        repo(&root.join("clones/alpha"));
        fs::create_dir_all(root.join("clones/alpha/src")).unwrap();

        let workspace = refreshed(&cache(vec![
            pattern(&root.join("clones")),
            pattern(&root.join("clones/*")),
        ]));

        assert_eq!(
            workspace.groups,
            vec![WorktreeGroup {
                dir: dir("code", root.join("clones"), ""),
                worktrees: vec![worktree(root.join("clones/alpha"), "main")],
            }]
        );
    }

    #[test]
    fn a_linked_worktree_outside_every_group_is_ungrouped() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        repo(&root.join("clones/alpha"));
        linked_worktree(
            &root.join("clones/alpha"),
            &root.join("elsewhere/fix"),
            "fix",
        );

        let workspace = refreshed(&cache(vec![pattern(&root.join("clones"))]));

        assert_eq!(
            workspace.ungrouped,
            vec![worktree(root.join("elsewhere/fix"), "fix")]
        );
    }

    #[test]
    fn a_repository_outside_the_groups_is_searched_when_asked() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        repo(&root.join("elsewhere/gamma"));
        let cache = cache(vec![pattern(&root.join("clones"))]);

        cache.refresh_worktrees(None::<&MockPtyBackend>, &[root.join("elsewhere/gamma")]);

        assert_eq!(
            plain(cache.workspace(Vec::new())).ungrouped,
            vec![worktree(root.join("elsewhere/gamma"), "main")]
        );
    }

    #[test]
    fn an_unscanned_worktree_is_added_unless_already_found() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        repo(&root.join("clones/alpha"));
        let cache = cache(vec![pattern(&root.join("clones"))]);
        cache.refresh_worktrees(None::<&MockPtyBackend>, &[]);
        let gone = WorkspaceWorktree {
            path: root.join("clones/gone"),
            branch: None,
            shell_live: false,
            build_dirs: None,
            repository: None,
        };
        let stray = WorkspaceWorktree {
            path: PathBuf::from("/nowhere/stray"),
            ..gone.clone()
        };
        let duplicate = WorkspaceWorktree {
            path: root.join("clones/alpha"),
            ..gone.clone()
        };

        let workspace = plain(cache.workspace(vec![gone.clone(), stray.clone(), duplicate]));

        assert_eq!(
            workspace.groups[0].worktrees,
            vec![worktree(root.join("clones/alpha"), "main"), gone]
        );
        assert_eq!(workspace.ungrouped, vec![stray]);
    }

    #[test]
    fn worktrees_of_one_repository_share_its_git_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        repo(&root.join("clones/alpha"));
        linked_worktree(&root.join("clones/alpha"), &root.join("clones/fix"), "fix");
        repo(&root.join("clones/beta"));
        let cache = cache(vec![pattern(&root.join("clones"))]);
        cache.refresh_worktrees(None::<&MockPtyBackend>, &[]);

        let worktrees = &cache.workspace(Vec::new()).groups[0].worktrees;

        assert_eq!(
            worktrees[0].repository,
            Some(root.join("clones/alpha/.git"))
        );
        assert_eq!(worktrees[2].repository, worktrees[0].repository);
        assert_eq!(worktrees[1].repository, Some(root.join("clones/beta/.git")));
    }

    #[test]
    fn a_new_shell_is_named_after_as_few_directories_as_tell_it_apart() {
        let home = Path::new("/home/tom");
        let names = |path: &str| -> Vec<String> {
            WorkspaceWorktree::pty_names(Some(home), Path::new(path), None)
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
        let names = WorkspaceWorktree::pty_names(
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
        let names: Vec<String> = dirs.iter().map(ProjectDir::name).collect();
        assert_eq!(names, ["gmq", "cruxy/komrade"]);
        let workspace = Workspace {
            projects: config.projects(),
            ..Workspace::default()
        };
        assert_eq!(workspace.aliases_of(&dirs[0]), ["gaslight"]);
        assert_eq!(workspace.aliases_of(&dirs[1]), ["cx/komrade"]);
        assert_eq!(
            config.name_of(&root.join("cruxy/gaslightmq/main")),
            Some("gmq/main".to_string())
        );
        assert_eq!(config.name_of(&root.join("elsewhere/main")), None);
    }

    #[test]
    fn a_project_owns_its_aliases_and_a_directory_only_names_its_project() {
        let config = projects(&[("cruxy", Vec::new(), &["cx"]), ("gmq", Vec::new(), &[])]);
        let workspace = Workspace {
            projects: config.projects(),
            ..Workspace::default()
        };

        assert_eq!(
            workspace.projects,
            Project::by_name([project("cruxy", &["cx"]), project("gmq", &[])])
        );
        assert_eq!(
            workspace.aliases_of(&dir(
                "cruxy",
                PathBuf::from("/git/cruxy/komrade"),
                "komrade"
            )),
            ["cx/komrade"]
        );
        assert_eq!(
            workspace.aliases_of(&dir("cruxy", PathBuf::from("/git/cruxy"), "")),
            ["cx"]
        );
        assert!(
            workspace
                .aliases_of(&dir("gmq", PathBuf::from("/git/gmq"), ""))
                .is_empty()
        );
    }

    #[test]
    fn worktrees_called_the_same_each_get_their_own_shell() {
        let pty = MockPtyBackend::new();
        let komrade = Path::new("/git/komrade/main");
        let herdr = Path::new("/git/herdr/main");

        let first = WorkspaceWorktree::open_shell(&pty, komrade, None).unwrap();
        let second = WorkspaceWorktree::open_shell(&pty, herdr, None).unwrap();
        let again = WorkspaceWorktree::open_shell(&pty, komrade, None).unwrap();

        assert_eq!(first.name(), &PtyName::new("main"));
        assert_eq!(second.name(), &PtyName::new("herdr/main"));
        assert_eq!(again.name(), first.name());
        assert_eq!(pty.spawns().len(), 2);
    }

    #[test]
    fn a_shell_started_by_hand_in_a_worktree_is_opened_instead_of_a_new_one() {
        let pty = MockPtyBackend::new().with_alive_at("/git/komrade/main", "notes");

        let shell =
            WorkspaceWorktree::open_shell(&pty, Path::new("/git/komrade/main"), None).unwrap();

        assert_eq!(shell.name(), &PtyName::new("notes"));
        assert!(pty.spawns().is_empty());
    }

    #[test]
    fn tmux_sessions_that_belong_to_a_worktree_are_not_other_sessions() {
        let workspace = Workspace {
            projects: Project::by_name([project("work", &[])]),
            groups: vec![WorktreeGroup {
                dir: dir("work", PathBuf::from("/work"), ""),
                worktrees: vec![
                    worktree(PathBuf::from("/work/komrade/main"), "main"),
                    worktree(PathBuf::from("/work/herdr/main"), "main"),
                ],
            }],
            ungrouped: Vec::new(),
        };
        let tmux = |name: &str, path: &str, belongs_to: Option<&str>| TmuxSession {
            name: name.to_string(),
            path: PathBuf::from(path),
            belongs_to: belongs_to.map(PathBuf::from),
            ..TmuxSession::default()
        };
        let notes = tmux("notes", "/work", None);
        let same_name = tmux("main", "/elsewhere/main", None);

        let others = workspace.other_tmux_sessions(
            vec![
                tmux("komrade", "/work/komrade/main", Some("/work/komrade/main")),
                tmux("by-hand", "/work/herdr/main", None),
                tmux("fix-login", "/work/fix-login", None),
                notes.clone(),
                same_name.clone(),
            ],
            &[PtyName::new("fix-login")],
        );

        assert_eq!(others, vec![notes, same_name]);
    }

    #[test]
    fn refresh_reports_changes_and_shell_liveness() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        repo(&root.join("my.app"));
        let cache = cache(vec![pattern(&root)]);
        let name = PtyName::new("my_app");
        let pty = MockPtyBackend::new().with_alive_at(root.join("my.app"), name.clone());

        assert!(cache.refresh_worktrees(Some(&pty), &[]));
        assert!(cache.workspace(Vec::new()).groups[0].worktrees[0].shell_live);
        assert!(!cache.refresh_worktrees(Some(&pty), &[]));

        pty.mark_dead(&name);
        assert!(cache.refresh_worktrees(Some(&pty), &[]));
        assert!(!cache.workspace(Vec::new()).groups[0].worktrees[0].shell_live);
    }

    #[test]
    fn build_dirs_are_the_ignored_ones_at_any_depth() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("target/debug")).unwrap();
        fs::write(dir.join("target/a"), [0u8; 10]).unwrap();
        fs::write(dir.join("target/debug/b"), [0u8; 5]).unwrap();
        fs::create_dir_all(dir.join("console/node_modules")).unwrap();
        fs::write(dir.join("console/node_modules/pkg"), [0u8; 7]).unwrap();
        fs::create_dir_all(dir.join("src/target")).unwrap();
        fs::write(dir.join("src/target/tracked.rs"), [0u8; 3]).unwrap();
        let git = MockGitBackend::new(dir.to_path_buf())
            .with_ignored("target")
            .with_ignored("console/node_modules");

        assert_eq!(
            BuildDirs::measure(dir, &git),
            BuildDirs::new(vec![
                BuildDir {
                    path: PathBuf::from("console/node_modules"),
                    bytes: 7,
                },
                BuildDir {
                    path: PathBuf::from("target"),
                    bytes: 15,
                },
            ])
        );
    }

    #[test]
    fn build_dirs_inside_a_match_or_a_nested_repository_are_not_searched() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("node_modules/pkg/node_modules")).unwrap();
        fs::create_dir_all(dir.join("vendor/.git")).unwrap();
        fs::create_dir_all(dir.join("vendor/target")).unwrap();

        assert_eq!(
            BuildDirs::candidates(dir),
            vec![PathBuf::from("node_modules")]
        );
    }

    #[test]
    fn removing_build_dirs_frees_their_bytes_and_leaves_the_rest() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::write(dir.join("target/a"), [0u8; 10]).unwrap();
        fs::create_dir_all(dir.join("src/target")).unwrap();
        let git = MockGitBackend::new(dir.to_path_buf()).with_ignored("target");
        let build_dirs = BuildDirs::measure(dir, &git);

        assert_eq!(build_dirs.remove(dir).unwrap().bytes, 10);
        assert!(!dir.join("target").exists());
        assert!(dir.join("src/target").exists());
        assert_eq!(build_dirs.remove(dir).unwrap().bytes, 10);
    }

    #[test]
    fn a_build_dir_with_a_repository_in_it_stays_and_is_told() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("app");
        repo(&dir);
        fs::write(dir.join(".gitignore"), "target/\n").unwrap();
        let built = |package: &str| {
            let target = dir.join(package).join("target");
            fs::create_dir_all(&target).unwrap();
            fs::write(target.join("out"), [0u8; 10]).unwrap();
            target
        };
        repo(&built("clone").join("deep/r"));
        let worktree = built("worktree").join("wt");
        fs::create_dir_all(&worktree).unwrap();
        fs::write(worktree.join(".git"), "gitdir: /elsewhere\n").unwrap();
        let bare = built("bare").join("r.git");
        for part in ["objects", "refs"] {
            fs::create_dir_all(bare.join(part)).unwrap();
        }
        fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let closed = built("closed").join("closed");
        fs::create_dir_all(&closed).unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        let plain = built("plain");

        let git = GitoxideBackend::open(Some(&dir), HashMap::new()).unwrap();
        let measured = BuildDirs::measure(&dir, &git);
        let cleaned = BuildDirs::clean(&dir, HashMap::new());
        let came_since = BuildDirs::new(vec![BuildDir {
            path: "clone/target".into(),
            bytes: 10,
        }])
        .remove(&dir);
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();

        let kept = ["bare", "clone", "closed", "worktree"].map(|it| Path::new(it).join("target"));
        assert_eq!(measured.bytes(), 10);
        assert_eq!(
            cleaned.unwrap(),
            CleanedBuildDirs {
                bytes: 10,
                kept: kept.to_vec(),
            }
        );
        assert_eq!(came_since.unwrap().kept, [Path::new("clone/target")]);
        assert!(kept.iter().all(|it| dir.join(it).join("out").exists()));
        assert!(!plain.exists());
    }

    #[test]
    fn cleaning_deletes_only_the_ignored_build_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("app");
        repo(&dir);
        fs::write(dir.join(".gitignore"), "/target/\n").unwrap();
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::write(dir.join("target/a"), [0u8; 10]).unwrap();
        fs::create_dir_all(dir.join("src/target")).unwrap();
        fs::write(dir.join("src/target/kept.rs"), [0u8; 3]).unwrap();

        assert_eq!(BuildDirs::clean(&dir, HashMap::new()).unwrap().bytes, 10);
        assert!(!dir.join("target").exists());
        assert!(dir.join("src/target/kept.rs").exists());
        assert!(matches!(
            BuildDirs::clean(tmp.path(), HashMap::new()),
            Err(CleanBuildDirsError::NotAWorktree { .. })
        ));
    }

    #[test]
    fn build_dirs_of_one_worktree_are_measured_again_on_request() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let dir = root.join("app");
        repo(&dir);
        fs::write(dir.join(".gitignore"), "target/\n").unwrap();
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::write(dir.join("target/a"), [0u8; 10]).unwrap();
        let cache = cache(vec![pattern(&root)]);
        cache.refresh_worktrees(None::<&MockPtyBackend>, &[]);
        cache.refresh_build_dirs();

        fs::remove_dir_all(dir.join("target")).unwrap();
        assert!(!cache.refresh_build_dirs_of(&[root.join("other")]));
        assert!(cache.refresh_build_dirs_of(std::slice::from_ref(&dir)));

        assert_eq!(
            cache.workspace(Vec::new()).groups[0].worktrees[0].build_dirs,
            Some(BuildDirs::default())
        );
    }

    #[test]
    fn measured_build_dirs_survive_a_worktree_refresh() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let dir = root.join("app");
        repo(&dir);
        fs::write(dir.join(".gitignore"), "node_modules/\n").unwrap();
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        fs::write(dir.join("node_modules/pkg"), [0u8; 7]).unwrap();
        let cache = cache(vec![pattern(&root)]);
        cache.refresh_worktrees(None::<&MockPtyBackend>, &[]);

        assert!(cache.refresh_build_dirs());
        assert!(!cache.refresh_build_dirs());
        cache.refresh_worktrees(None::<&MockPtyBackend>, &[]);

        assert_eq!(
            cache.workspace(Vec::new()).groups[0].worktrees[0].build_dirs,
            Some(BuildDirs::new(vec![BuildDir {
                path: PathBuf::from("node_modules"),
                bytes: 7,
            }]))
        );
    }
}
