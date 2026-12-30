use crate::cmd::session::named::short_id;
use crate::fmt::output::Output;
use crate::fmt::table::Table;
use komrade_sessions_client::{Agent, AgentState, BlockedOn, Session, SessionRole, TerminalState};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The sessions as `komrade session list` prints them.
pub struct Listed {
    pub sessions: Vec<Session>,
    pub checks: Checks,
    pub names: Names,
}

/// Whether the table says the name of each session, which tells the sessions of one workspace apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    Shown,
    LeftOut,
}

/// Whether the list says of each session if its tmux session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    Shown,
    Skipped,
}

impl Listed {
    fn records(&self) -> impl Iterator<Item = SessionRecord> {
        self.sessions
            .iter()
            .map(|session| SessionRecord::of(session, self.checks))
    }
}

impl Output for Listed {
    const KIND: &'static str = "sessions";
    type Record = SessionRecord;

    fn table(&self) -> Table {
        let mut headers = vec!["ID", "PATH", "BRANCH", "STATUS", "PROMPT"];
        if self.checks == Checks::Shown {
            headers.push("PTY");
        }
        if self.names == Names::Shown {
            headers.insert(1, "NAME");
        }
        headers.push("ROLE");
        headers.push("AGENT");
        let mut table = Table::new().headers(headers);
        for (session, record) in self.sessions.iter().zip(self.records()) {
            let mut row = vec![
                short_id(session).to_owned(),
                short_path(&record.path),
                record.branch,
                match record.status {
                    SessionStatus::Ok => "ok",
                    SessionStatus::Stale => "stale",
                    SessionStatus::Unreachable => "unreachable",
                }
                .to_owned(),
                format!("\"{}\"", record.prompt),
            ];
            row.extend(record.checks.into_iter().map(|check| check.value));
            if self.names == Names::Shown {
                row.insert(1, session.name.clone());
            }
            row.push(
                match session.role {
                    SessionRole::Main => "main",
                    SessionRole::Other => "",
                }
                .to_owned(),
            );
            row.push(session.agent.map_or("", agent_word).to_owned());
            table = table.row(row);
        }
        table
    }

    fn records(&self) -> Vec<SessionRecord> {
        self.records().collect()
    }

    fn names(&self) -> Vec<String> {
        let ids = self.sessions.iter().map(|session| session.id.to_string());
        ids.collect()
    }
}

/// What an agent does, in words.
pub fn agent_word(agent: Agent) -> &'static str {
    match agent.status {
        AgentState::Idle => "idle",
        AgentState::Working => "works",
        AgentState::Done => "done",
        AgentState::Blocked {
            on: Some(BlockedOn::Question),
        } => "waits for you",
        AgentState::Blocked { .. } => "blocked",
        AgentState::Error => "failed",
    }
}

/// `path`, shortened for display: `~/g/t/k/main` for `/Users/tom/git/tomverelst/komrade/main`.
fn short_path(path: &Path) -> String {
    let below_home = std::env::home_dir()
        .and_then(|home| Some(Path::new("~").join(path.strip_prefix(home).ok()?)));
    let shown = below_home.as_deref().unwrap_or(path).display().to_string();
    let parts: Vec<&str> = shown.split('/').filter(|part| !part.is_empty()).collect();
    let [first, between @ .., last] = &parts[..] else {
        return shown;
    };
    if between.is_empty() {
        return shown;
    }
    let mut short = vec![(*first).to_owned()];
    short.extend(between.iter().map(|part| part.chars().take(1).collect()));
    short.push((*last).to_owned());
    short.join("/")
}

/// A session as `komrade session list -o json` prints it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionRecord {
    pub id: String,
    pub path: PathBuf,
    /// Empty when no worktree was made for it.
    pub branch: String,
    pub status: SessionStatus,
    pub prompt: String,
    pub created_at: String,
    pub tmux_session: String,
    pub checks: Vec<CheckRecord>,
    /// Left out when it is not the main session of its workspace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<SessionRole>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Ok,
    Stale,
    /// Its directory cannot be looked at now, and may be there still.
    Unreachable,
}

/// Whether the tmux session of a session runs, as `pty`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckRecord {
    pub id: String,
    pub status: CheckStatusRecord,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatusRecord {
    Ok,
    Error,
}

impl CheckRecord {
    fn of(state: TerminalState) -> Self {
        let (status, value) = match state {
            TerminalState::Live => (CheckStatusRecord::Ok, "up"),
            TerminalState::Down | TerminalState::Gone => (CheckStatusRecord::Error, "down"),
            TerminalState::Unreachable => (CheckStatusRecord::Error, "unreachable"),
            TerminalState::Unknown => (CheckStatusRecord::Error, "unknown"),
        };
        Self {
            id: "pty".to_owned(),
            status,
            value: value.to_owned(),
        }
    }
}

impl SessionRecord {
    fn of(session: &Session, checks: Checks) -> Self {
        Self {
            id: session.id.to_string(),
            path: session.directory.clone(),
            branch: session.branch.clone().unwrap_or_default(),
            status: match session.state {
                TerminalState::Live | TerminalState::Down | TerminalState::Unknown => {
                    SessionStatus::Ok
                }
                TerminalState::Gone => SessionStatus::Stale,
                TerminalState::Unreachable => SessionStatus::Unreachable,
            },
            prompt: session.prompt.clone().unwrap_or_default(),
            created_at: session.started_at.to_rfc3339(),
            tmux_session: session.terminal.clone(),
            checks: match checks {
                Checks::Shown => vec![CheckRecord::of(session.state)],
                Checks::Skipped => Vec::new(),
            },
            role: (session.role == SessionRole::Main).then_some(session.role),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_sessions_client::{AgentCli, Place};

    #[test]
    fn the_table_says_the_name_of_a_session_only_when_it_is_shown() {
        let mut listed = listed();
        let row = |table: &Table| table.rows[0].join(" | ");

        let with_names = listed.table();
        listed.names = Names::LeftOut;
        let without = listed.table();

        assert_eq!(
            with_names.headers,
            [
                "ID", "NAME", "PATH", "BRANCH", "STATUS", "PROMPT", "PTY", "ROLE", "AGENT"
            ]
        );
        assert_eq!(
            row(&with_names),
            "a1b2c3d4 | claude | /tmp/feat-login | feat/login | ok | \"add login form\" | up | main | works"
        );
        assert_eq!(
            without.headers,
            [
                "ID", "PATH", "BRANCH", "STATUS", "PROMPT", "PTY", "ROLE", "AGENT"
            ]
        );
        assert_eq!(
            row(&without),
            "a1b2c3d4 | /tmp/feat-login | feat/login | ok | \"add login form\" | up | main | works"
        );
    }

    fn listed() -> Listed {
        Listed {
            sessions: vec![Session {
                id: "a1b2c3d4".into(),
                place: Place::Free,
                name: "claude".into(),
                terminal: "feat-login".into(),
                state: TerminalState::Live,
                directory: "/tmp/feat-login".into(),
                branch: Some("feat/login".into()),
                prompt: Some("add login form".into()),
                started_at: "2026-06-25T14:32:00Z".parse().unwrap(),
                agent: Some(Agent {
                    cli: AgentCli::Claude,
                    status: AgentState::Working,
                    since: "2026-06-25T14:33:00Z".parse().unwrap(),
                }),
                conversation: None,
                role: SessionRole::Main,
            }],
            checks: Checks::Shown,
            names: Names::Shown,
        }
    }

    #[test]
    fn the_json_of_a_session_is_what_scripts_read_and_says_nothing_of_its_agent() {
        let mut listed = listed();
        let json = |listed: &Listed| serde_json::to_value(Output::records(listed)).unwrap();
        let printed = |checks| {
            serde_json::json!([{
                "id": "a1b2c3d4",
                "path": "/tmp/feat-login",
                "branch": "feat/login",
                "status": "ok",
                "prompt": "add login form",
                "created_at": "2026-06-25T14:32:00+00:00",
                "tmux_session": "feat-login",
                "checks": checks,
                "role": "main",
            }])
        };

        let pty = serde_json::json!([{ "id": "pty", "status": "ok", "value": "up" }]);
        assert_eq!(json(&listed), printed(pty));
        listed.checks = Checks::Skipped;
        assert_eq!(json(&listed), printed(serde_json::json!([])));
        listed.sessions[0].role = SessionRole::Other;
        assert_eq!(json(&listed)[0].get("role"), None);
    }

    #[test]
    fn a_long_path_is_shown_by_the_first_letter_of_each_directory() {
        assert_eq!(
            short_path(Path::new("/srv/git/komrade/main")),
            "srv/g/k/main"
        );
        assert_eq!(short_path(Path::new("/srv/main")), "/srv/main");
    }
}
