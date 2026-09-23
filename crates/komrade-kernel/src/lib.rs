//! Identifiers shared across komrade's layers and wire specs.
//!
//! Only identifiers that both the machine and factory layers (and the specs)
//! must agree on live here; domain types live with their domain.

mod session;

pub use session::SessionId;
