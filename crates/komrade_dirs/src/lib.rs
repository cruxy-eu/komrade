//! Where komrade keeps its files.
//!
//! [`KomradeDirs`] is resolved once, from the environment, by a binary; the
//! libraries receive the paths they need and never read the environment.
//! [`RepoDir`] is the komrade-owned part of a repository.

use std::path::{Path, PathBuf};

/// The user's home directory could not be found, so neither could komrade's
/// directories.
#[derive(Debug, thiserror::Error)]
#[error("cannot locate komrade's directories: no home directory")]
pub struct NoHomeDir;

/// komrade's per-user directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KomradeDirs {
    config: PathBuf,
    data: PathBuf,
    state: PathBuf,
    runtime: PathBuf,
}

impl KomradeDirs {
    /// The directories for the current user:
    ///
    /// - config: `$XDG_CONFIG_HOME/komrade`, or `~/.config/komrade`;
    /// - data: the platform data dir plus `komrade` (`~/.local/share/komrade`
    ///   on Linux, `~/Library/Application Support/komrade` on macOS);
    /// - state: `$XDG_STATE_HOME/komrade`, or `~/.local/state/komrade`, on
    ///   every platform, so scripts find what the daemon writes there;
    /// - runtime: `$XDG_RUNTIME_DIR/komrade`, or the data dir.
    pub fn from_env() -> Result<Self, NoHomeDir> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|home| home.join(".config")))
            .ok_or(NoHomeDir)?
            .join("komrade");
        let data = dirs::data_dir().ok_or(NoHomeDir)?.join("komrade");
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|home| home.join(".local").join("state")))
            .ok_or(NoHomeDir)?
            .join("komrade");
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(|dir| PathBuf::from(dir).join("komrade"))
            .unwrap_or_else(|| data.clone());
        Ok(Self {
            config,
            data,
            state,
            runtime,
        })
    }

    /// All directories under `root` (`config/`, `data/`, `state/`, `run/`),
    /// for tests and isolated setups.
    pub fn at(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            runtime: root.join("run"),
        }
    }

    /// The user config file, `config.toml`.
    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// The user's agent definitions, one `<id>.md` per agent.
    pub fn agents(&self) -> PathBuf {
        self.config.join("agents")
    }

    /// The session registry, one `<id>.toml` per session.
    pub fn sessions(&self) -> PathBuf {
        self.data.join("sessions")
    }

    /// What was opened last, for the session picker.
    pub fn recent(&self) -> PathBuf {
        self.data.join("recent.toml")
    }

    /// The daemon's secret key: which machine it is to the others.
    pub fn secret_key(&self) -> PathBuf {
        self.data.join("secret.key")
    }

    /// The machines the daemon trusts.
    pub fn machines(&self) -> PathBuf {
        self.config.join("machines.toml")
    }

    /// Where a daemon kept what it was last told to poll before its archive did, which takes it over once.
    pub fn former_polling(&self) -> PathBuf {
        self.data.join("polling.toml")
    }

    /// The codes of the repositories, of the projects and of those in the
    /// user's config that are one repository, written by the daemon for scripts: one `code<TAB>url` per line.
    pub fn repo_codes(&self) -> PathBuf {
        self.state.join("repo-codes")
    }

    /// Review's own clones: a bare clone for each repository, which review alone writes.
    pub fn review_clones(&self) -> PathBuf {
        self.data.join("review").join("clones")
    }

    /// Where the directories of the projects are made that name none, unless the configuration says where.
    pub fn projects(&self) -> PathBuf {
        self.data.join("projects")
    }

    /// The settings of komrade HQ, the desktop app: its Display options among them.
    pub fn hq_settings(&self) -> PathBuf {
        self.config.join("hq.toml")
    }

    /// The workspaces that I opened last in komrade HQ, which its command palette lists first.
    pub fn hq_recently_opened(&self) -> PathBuf {
        self.data.join("hq-recently-opened.toml")
    }

    /// What I left in front in each workspace in komrade HQ, for its own window alone.
    pub fn hq_in_front(&self) -> PathBuf {
        self.data.join("hq-in-front.toml")
    }

    /// The lock of the one komrade HQ that is open for the daemon on the socket `daemon`, which the system lets go of when
    /// that app ends. The file itself says nothing.
    pub fn hq_lock(&self, daemon: &Path) -> PathBuf {
        self.runtime.join(format!("{}.lock", hq_of(daemon)))
    }

    /// The Unix socket on which that komrade HQ is asked to bring its window to the front.
    pub fn hq_socket(&self, daemon: &Path) -> PathBuf {
        self.runtime.join(format!("{}.sock", hq_of(daemon)))
    }

    /// The archive of the daemon: the database in which komrade keeps what it must not lose.
    pub fn archive_database(&self) -> PathBuf {
        self.data.join("archive.db")
    }

    /// The copies of the archive, each of before a new komrade changed its tables.
    pub fn archive_backups(&self) -> PathBuf {
        self.data.join("backups")
    }

    /// Where the archive was kept before it had its name, as `workspace.db`: a daemon moves it to
    /// [`archive_database`](Self::archive_database) once.
    pub fn former_workspace_database(&self) -> PathBuf {
        self.data.join("workspace.db")
    }

    /// The factory database.
    pub fn database(&self) -> PathBuf {
        self.data.join("komrade.db")
    }

    /// The log file of the daemon called `name` (e.g. `daemon`), for when it
    /// runs as a service.
    pub fn log(&self, name: &str) -> PathBuf {
        self.data.join(format!("{name}.log"))
    }

    /// What the hooks of the agents left, which goes with each session.
    pub fn agent_files(&self) -> PathBuf {
        self.runtime.join("agent-files")
    }

    /// What agents ask me in their dialogs and what I answered there, until the archive has it. The runtime directory may be
    /// gone before that, with the machine or my last login.
    pub fn dialogs(&self) -> PathBuf {
        self.state.join("dialogs")
    }

    /// The plugin that hands the agent CLI called `cli` komrade's hooks.
    pub fn agent_plugin(&self, cli: &str) -> PathBuf {
        self.data.join("agent-plugins").join(cli)
    }

    /// The Unix socket of the daemon called `name` (e.g. `daemon`).
    pub fn socket(&self, name: &str) -> PathBuf {
        self.runtime.join(format!("{name}.sock"))
    }
}

/// What the files of the komrade HQ for `daemon` are called. The path of a Unix socket may have about a hundred bytes, so the
/// one of the daemon is hashed: with FNV-1a, as two builds have to find the same name.
fn hq_of(daemon: &Path) -> String {
    let bytes = daemon.as_os_str().as_encoded_bytes();
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("hq-{hash:016x}")
}

/// The komrade-owned files of a repository (or worktree) rooted at a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoDir {
    root: PathBuf,
}

impl RepoDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The repository's config file, `.komrade.toml`.
    pub fn config_file(&self) -> PathBuf {
        self.root.join(".komrade.toml")
    }

    /// The repository's agent definitions, `.komrade/agents/`.
    pub fn agents(&self) -> PathBuf {
        self.root.join(".komrade").join("agents")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_live_in_their_directories() {
        let dirs = KomradeDirs::at("/k");
        assert_eq!(dirs.config_file(), Path::new("/k/config/config.toml"));
        assert_eq!(dirs.agents(), Path::new("/k/config/agents"));
        assert_eq!(dirs.sessions(), Path::new("/k/data/sessions"));
        assert_eq!(dirs.database(), Path::new("/k/data/komrade.db"));
        assert_eq!(dirs.socket("daemon"), Path::new("/k/run/daemon.sock"));
        assert_eq!(dirs.agent_files(), Path::new("/k/run/agent-files"));
        assert_eq!(dirs.dialogs(), Path::new("/k/state/dialogs"));
        assert_eq!(
            dirs.agent_plugin("claude"),
            Path::new("/k/data/agent-plugins/claude")
        );
        assert_eq!(dirs.log("daemon"), Path::new("/k/data/daemon.log"));
        assert_eq!(dirs.secret_key(), Path::new("/k/data/secret.key"));
        assert_eq!(dirs.machines(), Path::new("/k/config/machines.toml"));
        assert_eq!(dirs.repo_codes(), Path::new("/k/state/repo-codes"));
        assert_eq!(dirs.review_clones(), Path::new("/k/data/review/clones"));
        assert_eq!(dirs.projects(), Path::new("/k/data/projects"));
        assert_eq!(dirs.archive_database(), Path::new("/k/data/archive.db"));
        assert_eq!(dirs.archive_backups(), Path::new("/k/data/backups"));
        assert_eq!(
            dirs.former_workspace_database(),
            Path::new("/k/data/workspace.db")
        );
        assert_eq!(dirs.former_polling(), Path::new("/k/data/polling.toml"));
        assert_eq!(dirs.hq_settings(), Path::new("/k/config/hq.toml"));
        assert_eq!(
            dirs.hq_recently_opened(),
            Path::new("/k/data/hq-recently-opened.toml")
        );
        assert_eq!(dirs.hq_in_front(), Path::new("/k/data/hq-in-front.toml"));
    }

    #[test]
    fn each_daemon_has_an_hq_of_its_own_and_every_build_finds_the_same_one() {
        let dirs = KomradeDirs::at("/k");
        let (one, other) = (Path::new("a"), Path::new("/run/other.sock"));
        // The hash of "a" that the authors of FNV publish.
        assert_eq!(
            dirs.hq_lock(one),
            Path::new("/k/run/hq-af63dc4c8601ec8c.lock")
        );
        assert_eq!(
            dirs.hq_socket(one),
            Path::new("/k/run/hq-af63dc4c8601ec8c.sock")
        );
        assert_ne!(dirs.hq_lock(one), dirs.hq_lock(other));
        assert_ne!(dirs.hq_socket(one), dirs.hq_socket(other));
    }

    #[test]
    fn repo_files_live_in_the_repo() {
        let repo = RepoDir::new("/src/app");
        assert_eq!(repo.config_file(), Path::new("/src/app/.komrade.toml"));
        assert_eq!(repo.agents(), Path::new("/src/app/.komrade/agents"));
    }
}
