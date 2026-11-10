use crate::SessionSummary;
use serde::{Deserialize, Serialize};

/// Everything on this machine in one read: its sessions and the worktrees
/// under the configured workspace roots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub sessions: Vec<OverviewSession>,
    pub worktrees: Vec<OverviewWorktree>,
}

/// A session, with where it lives and whether it runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverviewSession {
    #[serde(flatten)]
    pub summary: SessionSummary,
    /// The session's worktree.
    pub path: String,
    /// Whether the session's tmux session runs.
    pub live: bool,
}

/// A worktree found under the workspace roots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverviewWorktree {
    pub path: String,
    /// Absent when HEAD is detached or unborn.
    pub branch: Option<String>,
    /// Whether a tmux session named after the worktree runs.
    pub live: bool,
    /// Absent until the sizes have been measured.
    pub sizes: Option<OverviewSizes>,
}

/// The disk a worktree's build output takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewSizes {
    /// Absent when the worktree has no `target/`.
    pub target_bytes: Option<u64>,
    /// Absent when the worktree has no `node_modules/`.
    pub node_modules_bytes: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionId;

    #[test]
    fn overview_roundtrip() {
        let overview = Overview {
            sessions: vec![OverviewSession {
                summary: SessionSummary {
                    id: SessionId::from("a1b2c3d4"),
                    branch: "feat/login".to_string(),
                    prompt: "add login form".to_string(),
                    created_at: "2026-06-25T14:32:00Z".to_string(),
                    is_stale: false,
                },
                path: "/work/app-login".to_string(),
                live: true,
            }],
            worktrees: vec![OverviewWorktree {
                path: "/work/app".to_string(),
                branch: Some("main".to_string()),
                live: false,
                sizes: Some(OverviewSizes {
                    target_bytes: Some(1024),
                    node_modules_bytes: None,
                }),
            }],
        };
        let json = serde_json::to_string(&overview).unwrap();
        assert_eq!(
            json,
            r#"{"sessions":[{"id":"a1b2c3d4","branch":"feat/login","prompt":"add login form","created_at":"2026-06-25T14:32:00Z","is_stale":false,"path":"/work/app-login","live":true}],"worktrees":[{"path":"/work/app","branch":"main","live":false,"sizes":{"target_bytes":1024,"node_modules_bytes":null}}]}"#
        );
        let back: Overview = serde_json::from_str(&json).unwrap();
        assert_eq!(back, overview);
    }
}
