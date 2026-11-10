use crate::SessionId;
use serde::{Deserialize, Serialize};

/// Everything on this machine in one read: its worktrees, each with its
/// sessions, in the configured workspace groups.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub groups: Vec<OverviewGroup>,
    /// The worktrees in no group.
    pub ungrouped: Vec<OverviewWorktree>,
}

/// What changed on the machine, for the daemon to look at now instead of at
/// its next refresh.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RefreshOverviewRequest {
    /// The worktrees whose build directories changed.
    pub worktrees: Vec<String>,
}

/// A directory grouping worktrees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverviewGroup {
    pub path: String,
    pub worktrees: Vec<OverviewWorktree>,
}

/// A worktree, with its sessions and build directories.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverviewWorktree {
    pub path: String,
    /// Absent when HEAD is detached or unborn, or the worktree is gone.
    pub branch: Option<String>,
    /// Whether the shell opened for this worktree runs.
    pub shell_live: bool,
    /// Absent until the build directories have been measured.
    pub build_dirs: Option<Vec<OverviewBuildDir>>,
    pub sessions: Vec<OverviewSession>,
}

/// One build directory of a worktree and the disk it takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewBuildDir {
    /// Relative to the worktree, e.g. `api/target`.
    pub path: String,
    pub bytes: u64,
}

/// A session in a worktree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverviewSession {
    pub id: SessionId,
    pub branch: String,
    pub prompt: String,
    /// Creation time, RFC 3339.
    pub created_at: String,
    pub is_stale: bool,
    /// Whether the session's tmux session runs.
    pub live: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_roundtrip() {
        let overview = Overview {
            groups: vec![OverviewGroup {
                path: "/work/app".to_string(),
                worktrees: vec![OverviewWorktree {
                    path: "/work/app/login".to_string(),
                    branch: Some("feat/login".to_string()),
                    shell_live: false,
                    build_dirs: Some(vec![OverviewBuildDir {
                        path: "api/target".to_string(),
                        bytes: 1024,
                    }]),
                    sessions: vec![OverviewSession {
                        id: SessionId::from("a1b2c3d4"),
                        branch: "feat/login".to_string(),
                        prompt: "add login form".to_string(),
                        created_at: "2026-06-25T14:32:00Z".to_string(),
                        is_stale: false,
                        live: true,
                    }],
                }],
            }],
            ungrouped: vec![OverviewWorktree {
                path: "/elsewhere/tool".to_string(),
                branch: None,
                shell_live: true,
                build_dirs: None,
                sessions: Vec::new(),
            }],
        };
        let json = serde_json::to_string(&overview).unwrap();
        assert_eq!(
            json,
            r#"{"groups":[{"path":"/work/app","worktrees":[{"path":"/work/app/login","branch":"feat/login","shell_live":false,"build_dirs":[{"path":"api/target","bytes":1024}],"sessions":[{"id":"a1b2c3d4","branch":"feat/login","prompt":"add login form","created_at":"2026-06-25T14:32:00Z","is_stale":false,"live":true}]}]}],"ungrouped":[{"path":"/elsewhere/tool","branch":null,"shell_live":true,"build_dirs":null,"sessions":[]}]}"#
        );
        let back: Overview = serde_json::from_str(&json).unwrap();
        assert_eq!(back, overview);
    }
}
