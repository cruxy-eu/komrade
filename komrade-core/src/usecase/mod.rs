//! Use cases that orchestrate domain operations.

mod start_session;

pub use start_session::{start_session, StartSessionError, StartSessionInput, StartSessionResult};
