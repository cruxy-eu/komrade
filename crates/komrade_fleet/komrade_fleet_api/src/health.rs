//! How the daemon is doing, as a subject of its own, and the operation that changes what it polls.

use komrade_control_api::{Operation, Subject};
use serde::{Deserialize, Serialize};

use crate::Fleet;

/// The daemon, as a subject: `/api/fleet/subjects/daemon/stream`.
///
/// It is no part of the directory, so it is served also when the directory cannot be read. Following it does not count
/// as activity: it never keeps the daemon active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Daemon;

impl Subject for Daemon {
    type Feature = Fleet;
    const KIND: &'static str = "daemon";
    type Name = ThisDaemon;
    type State = Health;
    /// The whole health again, which is two fields.
    type Change = Health;
}

/// The name of the one daemon there is, the one that serves it: a query with nothing in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThisDaemon {}

/// How the daemon is doing: `{ "activity": "active", "github_polling": true }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub activity: Activity,
    /// Whether it asks GitHub for pull requests on its own while it is active.
    /// When not, it asks once each time someone starts reading the overview.
    pub github_polling: bool,
}

/// Whether the daemon keeps what it knows of its machine fresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Activity {
    /// Someone read the overview lately.
    Active,
    /// Nobody did, or the daemon was told to stop, so it refreshes nothing.
    Idle,
}

/// `change-polling`: change one thing of what the daemon polls. Answered with its health after that.
///
/// `{ "operation": "change-polling", "change": "stop" }`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangePolling {
    pub change: PollingChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PollingChange {
    /// Poll from now on, as a read of the overview would make it.
    Start,
    /// Poll nothing until the overview is read again.
    Stop,
    EnableGithub,
    DisableGithub,
}

impl Operation for ChangePolling {
    type Feature = Fleet;
    const NAME: &'static str = "change-polling";
    type Answer = Health;
    type Error = ChangePollingError;
}

/// Why the polling was not changed: there is no such case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ChangePollingError {}
