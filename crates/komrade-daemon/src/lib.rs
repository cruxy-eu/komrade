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
mod checkouts;
mod control;
mod convert;
mod error;
mod events;
mod factory_dirs;
mod machines;
mod mesh;
mod ops;
mod overview;
mod polling;
mod projects;
mod serve;
mod service;
mod sessions;

pub use agents::AgentDirs;
pub use checkouts::CheckoutReporter;
pub use control::{Control, ControlError, FeatureEvent};
pub use events::EventBus;
pub use factory_dirs::MachineFactoryDirs;
pub use kibernetika_controller_runtime::Nudge;
pub use mesh::CoreMachines;
pub use ops::{CoreIssues, CoreServer, CoreWorkflow, Reconciler};
pub use overview::{CoreOverview, OverviewRefresher};
pub use projects::projects_found;
pub use serve::{Listeners, ServeOpts, serve, serve_on};
pub use service::{Service, ServiceError, ServiceKind, ServiceManager};
pub use sessions::MachineSessions;
