//! The machine's worktrees across repositories: found under the configured
//! workspace roots and kept in a cache, so readers never wait on the scan.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use komrade_git::{GitBackend, GitoxideBackend};
use komrade_pty::{Pty, PtyBackend, PtyName};

use crate::config::{Config, WorkspaceConfig, WorkspaceRoot};
use crate::worktree::expand_path;

impl WorkspaceRoot {
    /// Every directory holding a `.git` entry no deeper than `depth` below
    /// this root. Symlinked directories are not followed.
    pub fn worktree_dirs(&self) -> Vec<PathBuf> {
        let root = expand_path(&self.path, Path::new("/"));
        let mut found = Vec::new();
        let mut pending = vec![(root, 1)];
        while let Some((dir, level)) = pending.pop() {
            if level > self.depth {
                continue;
            }
            if dir.join(".git").exists() {
                found.push(dir.clone());
            }
            if level == self.depth {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
                if is_dir && entry.file_name() != ".git" {
                    pending.push((entry.path(), level + 1));
                }
            }
        }
        found
    }
}

impl WorkspaceConfig {
    /// The worktree directories under all roots, sorted, each listed once.
    pub fn worktree_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self
            .roots
            .iter()
            .flat_map(WorkspaceRoot::worktree_dirs)
            .collect();
        dirs.sort();
        dirs.dedup();
        dirs
    }
}

/// A worktree found under the workspace roots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceWorktree {
    pub path: PathBuf,
    /// `None` when HEAD is detached or unborn, or the repository cannot be read.
    pub branch: Option<String>,
    /// Whether a tmux session named after the worktree runs.
    pub live: bool,
    /// `None` until the sizes have been measured.
    pub sizes: Option<WorktreeSizes>,
}

impl WorkspaceWorktree {
    /// The tmux session a plain worktree gets: named after its directory.
    pub fn pty_name(&self) -> PtyName {
        let dir_name = self
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        PtyName::new(dir_name.replace(['.', ':'], "_"))
    }
}

/// How much disk a worktree's build output takes, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorktreeSizes {
    /// `None` when the worktree has no `target/`.
    pub target: Option<u64>,
    /// `None` when the worktree has no `node_modules/`.
    pub node_modules: Option<u64>,
}

impl WorktreeSizes {
    /// Walk `worktree`'s `target/` and `node_modules/`. Slow on large trees.
    pub fn measure(worktree: &Path) -> Self {
        Self {
            target: Self::dir_bytes(&worktree.join("target")),
            node_modules: Self::dir_bytes(&worktree.join("node_modules")),
        }
    }

    fn dir_bytes(dir: &Path) -> Option<u64> {
        if !dir.is_dir() {
            return None;
        }
        let mut total = 0;
        let mut pending = vec![dir.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if metadata.is_dir() {
                    pending.push(entry.path());
                } else {
                    total += metadata.len();
                }
            }
        }
        Some(total)
    }
}

/// The last known worktrees of the workspace. Reading never touches the
/// disk; the `refresh_*` methods do, and are meant for a background task.
pub struct WorkspaceCache {
    config: WorkspaceConfig,
    git_options: HashMap<String, String>,
    worktrees: RwLock<Vec<WorkspaceWorktree>>,
}

impl WorkspaceCache {
    /// An empty cache over `config`'s workspace roots.
    pub fn new(config: &Config) -> Self {
        Self {
            config: config.workspace.clone(),
            git_options: config.git.options.clone(),
            worktrees: RwLock::new(Vec::new()),
        }
    }

    /// The worktrees as of the last refresh, sorted by path.
    pub fn worktrees(&self) -> Vec<WorkspaceWorktree> {
        self.worktrees.read().unwrap().clone()
    }

    /// Search the roots again and re-read each worktree's branch and tmux
    /// liveness, keeping the sizes already measured. Returns whether
    /// anything changed.
    pub fn refresh_worktrees<P: PtyBackend>(&self, pty: Option<&P>) -> bool {
        let known: HashMap<PathBuf, Option<WorktreeSizes>> = self
            .worktrees()
            .into_iter()
            .map(|worktree| (worktree.path, worktree.sizes))
            .collect();
        let fresh: Vec<WorkspaceWorktree> = self
            .config
            .worktree_dirs()
            .into_iter()
            .map(|path| {
                let mut worktree = WorkspaceWorktree {
                    branch: self.branch_at(&path),
                    sizes: known.get(&path).copied().flatten(),
                    live: false,
                    path,
                };
                worktree.live = pty
                    .and_then(|backend| backend.connect(&worktree.pty_name()).ok())
                    .is_some_and(|pty| pty.is_alive().unwrap_or(false));
                worktree
            })
            .collect();
        self.replace(|worktrees| *worktrees = fresh)
    }

    /// Measure the build output of every cached worktree. Returns whether
    /// anything changed.
    pub fn refresh_sizes(&self) -> bool {
        let measured: HashMap<PathBuf, WorktreeSizes> = self
            .worktrees()
            .into_iter()
            .map(|worktree| {
                let sizes = WorktreeSizes::measure(&worktree.path);
                (worktree.path, sizes)
            })
            .collect();
        self.replace(|worktrees| {
            for worktree in worktrees.iter_mut() {
                if let Some(sizes) = measured.get(&worktree.path) {
                    worktree.sizes = Some(*sizes);
                }
            }
        })
    }

    fn replace(&self, update: impl FnOnce(&mut Vec<WorkspaceWorktree>)) -> bool {
        let mut worktrees = self.worktrees.write().unwrap();
        let before = worktrees.clone();
        update(&mut worktrees);
        *worktrees != before
    }

    fn branch_at(&self, worktree: &Path) -> Option<String> {
        GitoxideBackend::open(Some(&worktree.to_path_buf()), self.git_options.clone())
            .ok()
            .and_then(|git| git.current_branch().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_pty::MockPtyBackend;
    use std::fs;

    fn root(path: &Path, depth: usize) -> WorkspaceRoot {
        WorkspaceRoot {
            path: path.to_string_lossy().into_owned(),
            depth,
        }
    }

    fn cache(roots: Vec<WorkspaceRoot>) -> WorkspaceCache {
        WorkspaceCache::new(&Config {
            workspace: WorkspaceConfig { roots },
            ..Config::default()
        })
    }

    fn worktree(dir: &Path) {
        fs::create_dir_all(dir.join(".git")).unwrap();
    }

    #[test]
    fn a_root_finds_git_entries_down_to_its_depth() {
        let tmp = tempfile::tempdir().unwrap();
        worktree(&tmp.path().join("alpha"));
        worktree(&tmp.path().join("group/beta"));
        fs::create_dir_all(tmp.path().join("plain")).unwrap();

        let shallow = root(tmp.path(), 2).worktree_dirs();
        assert_eq!(shallow, vec![tmp.path().join("alpha")]);

        let mut deep = root(tmp.path(), 3).worktree_dirs();
        deep.sort();
        assert_eq!(
            deep,
            vec![tmp.path().join("alpha"), tmp.path().join("group/beta")]
        );
    }

    #[test]
    fn a_git_file_marks_a_linked_worktree() {
        let tmp = tempfile::tempdir().unwrap();
        let linked = tmp.path().join("repo/feature");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join(".git"), "gitdir: ../.bare/worktrees/feature").unwrap();

        assert_eq!(root(tmp.path(), 3).worktree_dirs(), vec![linked]);
    }

    #[test]
    fn overlapping_roots_list_a_worktree_once() {
        let tmp = tempfile::tempdir().unwrap();
        worktree(&tmp.path().join("group/beta"));
        let config = WorkspaceConfig {
            roots: vec![root(tmp.path(), 3), root(&tmp.path().join("group"), 2)],
        };

        assert_eq!(config.worktree_dirs(), vec![tmp.path().join("group/beta")]);
    }

    #[test]
    fn a_missing_root_finds_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(root(&tmp.path().join("gone"), 2).worktree_dirs().is_empty());
    }

    #[test]
    fn sizes_sum_nested_files_and_tell_absent_from_empty() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("target/debug")).unwrap();
        fs::write(tmp.path().join("target/a"), [0u8; 10]).unwrap();
        fs::write(tmp.path().join("target/debug/b"), [0u8; 5]).unwrap();

        assert_eq!(
            WorktreeSizes::measure(tmp.path()),
            WorktreeSizes {
                target: Some(15),
                node_modules: None,
            }
        );
    }

    #[test]
    fn refresh_reports_changes_and_tmux_liveness() {
        let tmp = tempfile::tempdir().unwrap();
        worktree(&tmp.path().join("my.app"));
        let cache = cache(vec![root(tmp.path(), 2)]);
        let pty = MockPtyBackend::new().with_alive("my_app");

        assert!(cache.refresh_worktrees(Some(&pty)));
        assert_eq!(
            cache.worktrees(),
            vec![WorkspaceWorktree {
                path: tmp.path().join("my.app"),
                branch: None,
                live: true,
                sizes: None,
            }]
        );
        assert!(!cache.refresh_worktrees(Some(&pty)));

        pty.mark_dead(&PtyName::new("my_app"));
        assert!(cache.refresh_worktrees(Some(&pty)));
        assert!(!cache.worktrees()[0].live);
    }

    #[test]
    fn measured_sizes_survive_a_worktree_refresh() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("app");
        worktree(&dir);
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        fs::write(dir.join("node_modules/pkg"), [0u8; 7]).unwrap();
        let cache = cache(vec![root(tmp.path(), 2)]);
        cache.refresh_worktrees(None::<&MockPtyBackend>);

        assert!(cache.refresh_sizes());
        assert!(!cache.refresh_sizes());
        cache.refresh_worktrees(None::<&MockPtyBackend>);

        assert_eq!(
            cache.worktrees()[0].sizes,
            Some(WorktreeSizes {
                target: None,
                node_modules: Some(7),
            })
        );
    }
}
