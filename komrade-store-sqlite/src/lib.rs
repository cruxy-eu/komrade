//! Embedded SQLite persistence for komrade.

pub mod store;
pub mod ticket;

pub use store::{SqliteStore, StoreError};
pub use ticket::SqliteTicketRepository;
