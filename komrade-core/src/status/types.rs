use std::collections::HashMap;

/// Overall status of a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckStatus {
    Ok,
    Warning,
    Error,
}

/// Line-level diff statistics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDiffStats {
    pub lines_added: u32,
    pub lines_removed: u32,
}

/// A typed value in check result data.
#[derive(Debug, Clone, PartialEq)]
pub enum StatusValue {
    Int(i64),
    Text(String),
    Bool(bool),
    DiffStats(GitDiffStats),
}

/// Result of running a single status check against a session.
#[derive(Debug, Clone)]
pub struct CheckResult {
    pub check_id: String,
    pub status: CheckStatus,
    pub data: HashMap<String, StatusValue>,
}
