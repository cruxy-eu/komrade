//! Identifiers shared across komrade's layers and wire specs.
//!
//! Only identifiers that more than one district must agree on live here; domain types live with their domain.

mod repository;
mod session;

pub use repository::{Repository, RepositoryError};
pub use session::SessionId;
