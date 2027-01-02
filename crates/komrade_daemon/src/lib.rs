//! The komrade daemon: everything a daemon embeds, assembled from parts the
//! binaries build and inject.
//!
//! It holds the adapters that bind [`ServerOps`](komrade_api_server::ServerOps)
//! to the machine and factory layers, the domain ⇄ wire mapping, and serving.
//! It serves the [control plane](Control) on
//! its Unix socket, mounts its features from the parts it is handed, and is
//! the composition root of their events. It never opens stores or builds clients: the
//! `komrade` and `komrade-dev` binaries do, and hand the finished parts in.

mod activity;
mod agents;
mod agents_awaited;
mod agents_seen;
mod agents_starting;
mod askers;
mod checkouts;
mod configured_projects;
mod control;
mod convert;
mod couriers;
mod error;
mod event;
mod former_polling;
mod health;
mod journal;
mod left_dialogs;
mod machines;
mod made_worktrees;
mod mail_addresses;
mod mesh;
mod open_files;
mod ops;
mod pairing;
mod polling;
mod processes;
mod project_dirs;
mod question_refs;
mod repo_codes;
mod rows;
mod serve;
mod service;
mod sessions;
mod start;
mod token_key;
mod upkeep;
mod workspaces;

pub use agents::AgentDirs;
pub use agents_awaited::{LastStarts, StillStarting};
pub use checkouts::{CheckoutReporter, WorkspaceRows};
pub use control::{Control, ControlError};
pub use event::FeatureEvent;
pub use former_polling::read_former_polling;
pub use health::PollingHealth;
pub use kibernetika_controller_runtime::Nudge;
pub use made_worktrees::ClientIn;
pub use mesh::MeshPlace;
pub use open_files::raise_open_files;
pub use ops::{CoreIssues, CoreServer, CoreWorkflow, Reconciler};
pub use pairing::MeshPairing;
pub use project_dirs::MachineProjectDirs;
pub use repo_codes::RepoCodesFile;
pub use serve::{ListenError, Listeners, ServeOpts, serve, serve_on};
pub use service::{Lingering, Service, ServiceError, ServiceKind, ServiceManager, ServiceProcess};
pub use sessions::MachineSessions;
pub use token_key::token_key;
