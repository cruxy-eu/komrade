//! How the daemon of this machine is doing, and the contract that says so and changes what it polls.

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

/// The daemon of this machine, asked how it is doing. No question counts as activity.
pub trait DaemonHealth: Send + Sync {
    fn health(&self) -> Health;

    /// The health once it is another one than `seen`, which may be at once.
    fn health_after(&self, seen: Health) -> impl Future<Output = Health> + Send;

    /// Changes the polling, and returns the health after that.
    fn change_polling(&self, change: PollingChange) -> Health;
}
