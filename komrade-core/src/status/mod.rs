mod check;
mod types;

pub use check::{CheckRegistry, StatusCheck, StatusCheckError};
pub use types::{CheckResult, CheckStatus, GitDiffStats, StatusValue};
