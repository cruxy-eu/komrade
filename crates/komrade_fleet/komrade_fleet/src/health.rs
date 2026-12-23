//! How the daemon of this machine is doing, and the contract that says so and changes what it polls.

/// How the daemon is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Health {
    pub activity: Activity,
    /// Whether it asks GitHub for pull requests on its own while it is active.
    /// When not, it asks once each time someone starts reading the overview.
    pub github_polling: bool,
}

/// Whether the daemon keeps what it knows of its machine fresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Someone read the overview lately.
    Active,
    /// Nobody did, or the daemon was told to stop, so it refreshes nothing.
    Idle,
}

/// What to change of the polling of the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollingChange {
    /// Poll from now on, as a read of the overview would make it.
    Start,
    /// Poll nothing until the overview is read again.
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
