//! The `Machines` port: what the orchestrator needs from the machines that
//! run its sessions.
//!
//! Sessions are addressed by their owner (`issue/<n>`), which the machine
//! keeps opaque; each phase runs in a window of the owner's session.

use std::future::Future;

/// A window of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub name: String,
    pub state: WindowState,
}

/// Whether a window's command still runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    Running,
    /// The command ended with this exit status; the window keeps its output.
    Exited(i32),
}

/// What removing a session's worktree did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// The session, its worktree and branch are gone (or never existed).
    Removed,
    /// The worktree holds uncommitted or unpushed work, or another repository, so nothing was removed.
    Kept,
}

/// A machine operation failed.
#[derive(Debug, thiserror::Error)]
#[error("machine operation failed")]
pub struct MachineError;

/// The machines that run sessions.
pub trait Machines: Send + Sync {
    /// The windows of `owner`'s session; empty if it has none.
    fn windows(
        &self,
        owner: &str,
    ) -> impl Future<Output = exn::Result<Vec<Window>, MachineError>> + Send;

    /// Run `command` in a new window called `window` of `owner`'s session,
    /// starting the session (worktree and branch named after `title`) if
    /// `owner` has none.
    fn run(
        &self,
        owner: &str,
        title: &str,
        window: &str,
        command: &str,
    ) -> impl Future<Output = exn::Result<(), MachineError>> + Send;

    /// Kill the window called `window` of `owner`'s session.
    fn kill(
        &self,
        owner: &str,
        window: &str,
    ) -> impl Future<Output = exn::Result<(), MachineError>> + Send;

    /// The owners of this machine's sessions.
    fn owners(&self) -> impl Future<Output = exn::Result<Vec<String>, MachineError>> + Send;

    /// Remove `owner`'s session with its worktree and branch, unless the
    /// worktree holds work that would be lost.
    fn remove(
        &self,
        owner: &str,
    ) -> impl Future<Output = exn::Result<Removal, MachineError>> + Send;

    /// Let go of `owner`'s session: it keeps running as a plain session.
    fn orphan(&self, owner: &str) -> impl Future<Output = exn::Result<(), MachineError>> + Send;

    /// Rename the window called `window` of `owner`'s session to `to`.
    fn rename(
        &self,
        owner: &str,
        window: &str,
        to: &str,
    ) -> impl Future<Output = exn::Result<(), MachineError>> + Send;
}

/// A context that provides the machines.
pub trait HasMachines: Send + Sync {
    type Machines: Machines;

    /// The machines.
    fn machines(&self) -> Self::Machines;
}
