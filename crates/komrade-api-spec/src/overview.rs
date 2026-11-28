use crate::SessionId;
use serde::{Deserialize, Serialize};

/// Everything on this machine in one read: its worktrees, each with its
/// sessions, in the configured projects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub projects: Vec<OverviewProject>,
    /// The worktrees in no project.
    pub ungrouped: Vec<OverviewWorktree>,
    /// The tmux sessions komrade did not start: neither a session nor the
    /// shell of a worktree.
    #[serde(default)]
    pub tmux_sessions: Vec<OverviewTmuxSession>,
}

/// A tmux session komrade did not start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewTmuxSession {
    pub name: String,
    /// Whether a tmux client shows it.
    pub attached: bool,
    /// In window order.
    pub windows: Vec<OverviewTmuxWindow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewTmuxWindow {
    pub index: u32,
    pub name: String,
    /// Whether it is the session's current window.
    pub active: bool,
}

/// What changed on the machine, for the daemon to look at now instead of at
/// its next refresh.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RefreshOverviewRequest {
    /// The worktrees whose build directories changed.
    pub worktrees: Vec<String>,
    /// The worktrees whose pull requests changed.
    #[serde(default)]
    pub pull_requests: Vec<String>,
}

/// A project's directory and the worktrees in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverviewProject {
    pub path: String,
    /// What the directory is shown as, such as `gmq` or `cruxy/komrade`.
    pub name: String,
    /// More names it is found by.
    pub aliases: Vec<String>,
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
    /// The pull request of the worktree's branch: the open one, or else the
    /// newest. Absent when there is none or it is not known yet.
    pub pull_request: Option<OverviewPullRequest>,
    pub sessions: Vec<OverviewSession>,
}

/// A pull request on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewPullRequest {
    pub number: u64,
    pub title: String,
    pub state: OverviewPullRequestState,
    pub is_draft: bool,
    /// The branch it merges into.
    pub base: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverviewPullRequestState {
    Open,
    Merged,
    Closed,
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
            projects: vec![OverviewProject {
                path: "/work/app".to_string(),
                name: "app".to_string(),
                aliases: vec!["application".to_string()],
                worktrees: vec![OverviewWorktree {
                    path: "/work/app/login".to_string(),
                    branch: Some("feat/login".to_string()),
                    shell_live: false,
                    build_dirs: Some(vec![OverviewBuildDir {
                        path: "api/target".to_string(),
                        bytes: 1024,
                    }]),
                    pull_request: Some(OverviewPullRequest {
                        number: 83,
                        title: "add login".to_string(),
                        state: OverviewPullRequestState::Open,
                        is_draft: false,
                        base: "main".to_string(),
                        url: "https://github.com/acme/app/pull/83".to_string(),
                    }),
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
                pull_request: None,
                sessions: Vec::new(),
            }],
            tmux_sessions: vec![OverviewTmuxSession {
                name: "notes".to_string(),
                attached: true,
                windows: vec![OverviewTmuxWindow {
                    index: 0,
                    name: "zsh".to_string(),
                    active: true,
                }],
            }],
        };
        let json = serde_json::to_string(&overview).unwrap();
        assert_eq!(
            json,
            r#"{"projects":[{"path":"/work/app","name":"app","aliases":["application"],"worktrees":[{"path":"/work/app/login","branch":"feat/login","shell_live":false,"build_dirs":[{"path":"api/target","bytes":1024}],"pull_request":{"number":83,"title":"add login","state":"open","is_draft":false,"base":"main","url":"https://github.com/acme/app/pull/83"},"sessions":[{"id":"a1b2c3d4","branch":"feat/login","prompt":"add login form","created_at":"2026-06-25T14:32:00Z","is_stale":false,"live":true}]}]}],"ungrouped":[{"path":"/elsewhere/tool","branch":null,"shell_live":true,"build_dirs":null,"pull_request":null,"sessions":[]}],"tmux_sessions":[{"name":"notes","attached":true,"windows":[{"index":0,"name":"zsh","active":true}]}]}"#
        );
        let back: Overview = serde_json::from_str(&json).unwrap();
        assert_eq!(back, overview);
    }
}
