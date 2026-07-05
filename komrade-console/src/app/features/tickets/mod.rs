//! The tickets domain, as seen by the console: the api-spec wire types.
//!
//! The console renders `TicketSummary` directly; the alias keeps existing
//! call sites (`Ticket`, `TicketState`) readable. Mutations happen in the
//! in-memory store only — the server slice is read-only for now.

pub mod states;

pub use komrade_api_client::{TicketStateDto as TicketState, TicketSummary as Ticket};
pub use komrade_kernel::TicketId;
