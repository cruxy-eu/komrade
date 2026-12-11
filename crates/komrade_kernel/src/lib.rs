//! Identifiers shared across komrade's layers and wire specs.
//!
//! Only identifiers that more than one district must agree on live here; domain types live with their domain.

mod machine;
mod repository;
mod session;

pub use machine::{MachineName, MachineNameError};
pub use repository::{Repository, RepositoryError};
pub use session::SessionId;
