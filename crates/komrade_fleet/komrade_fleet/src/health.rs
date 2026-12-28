//! How the daemon of this machine is doing, what it was last told to poll, and the contract
//! that says the one and changes the other.

/// How the daemon is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Health {
    pub activity: Activity,
    /// Whether it asks GitHub anything.
    pub github_polling: bool,
}

/// Whether the daemon keeps the worktrees and the pull requests current.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// It does: somebody looks, or did or started it lately.
    Active,
    /// It rests: that was a while ago, or it was told to stop.
    Idle,
}

/// What to change of the polling of the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollingChange {
    /// Be active from now on, also with nobody looking.
    Start,
    /// Be idle until it is told to start or somebody opens a client.
    Stop,
    EnableGithub,
    DisableGithub,
}

/// What the daemon was last told to poll, for one that starts again to do the same. Without one it polls everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollingChoice {
    /// Told to stop, and not to start since, and nobody began to look.
    pub stopped: bool,
    /// Whether it asks GitHub anything.
    pub github: bool,
}

impl Default for PollingChoice {
    fn default() -> Self {
        Self {
            stopped: false,
            github: true,
        }
    }
}

/// The daemon of this machine, asked how it is doing. No question counts as activity.
pub trait DaemonHealth: Send + Sync {
    fn health(&self) -> Health;

    /// The health once it is another one than `seen`, which may be at once.
    fn health_after(&self, seen: Health) -> impl Future<Output = Health> + Send;

    /// Changes the polling, and returns the health after that, once the change was kept or could not be.
    fn change_polling(&self, change: PollingChange) -> impl Future<Output = Health> + Send;
}
