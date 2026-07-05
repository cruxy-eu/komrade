//! The application/usecase layer: commands and queries behind the api-server.

mod store;
mod traits;

pub use komrade_usecase_macros::{command, query};
pub use store::Store;
pub use traits::{Command, Event, FailureEvent, Query};
