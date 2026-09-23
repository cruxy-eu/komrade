//! The komrade daemon: everything a daemon embeds, assembled from parts the
//! binaries build and inject.
//!
//! It holds the adapters that bind [`ServerOps`](komrade_api_server::ServerOps)
//! to the machine and factory layers, the domain ⇄ wire mapping, and serving,
//! including the console bundle. It never opens stores or builds clients: the
//! `komrade` and `komrade-dev` binaries do, and hand the finished parts in.

mod console;
mod convert;
mod error;
mod events;
mod ops;
mod serve;

pub use events::EventBus;
pub use ops::{CoreIssues, CoreServer, CoreWorkflow};
pub use serve::{ServeOpts, default_socket, serve};
