//! What the hooks of an agent leave on disk, so that a daemon that did not hear them knows what the agent does.
//!
//! For each session with an agent there are two files in one directory, which only I can read:
//!
//! | File | Is |
//! |---|---|
//! | `<id>.toml` | What is known of the agent, an [`AgentStanding`], without anything that was said. It is replaced whole. |
//! | `<id>.running` | Empty. Whoever started the agent holds a lock on it while the agent runs, which the system lets go of however that process ends. |
//!
//! It is no state that komrade keeps: it lies in the runtime directory, goes with its session, and says nothing once
//! something later was heard.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_agents::{AgentCli, AgentState, BlockedOn};
use komrade_kernel::SessionId;
use komrade_session::{AgentReport, AgentStanding, AgentStatus, HelperBlocked};
use serde::{Deserialize, Serialize};

/// Held while a file is replaced, because the hooks of one agent run next to each other.
const WRITING: &str = "writing.lock";

/// The files in one directory. Every call waits for the disk.
#[derive(Debug, Clone)]
pub struct AgentFiles {
    directory: PathBuf,
}

/// The agent of a session runs for as long as this is held.
#[derive(Debug)]
pub struct AgentRuns {
    _lock: File,
}

/// Why a file was not read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentFilesError {
    #[error("`{id}` is no ID of a session")]
    NoSessionId { id: SessionId },
    #[error("an agent runs in this session")]
    AgentRuns,
    #[error("`{path}` cannot be used: {reason}")]
    Disk { path: String, reason: String },
}

impl AgentFiles {
    /// Those in `directory`, which is made when something is written.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    /// Takes `report` of the agent of `session`.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when what is known was not read or not written. It is as it was then.
    pub fn take(&self, session: &SessionId, report: AgentReport) -> Result<(), AgentFilesError> {
        let path = self.file(session, "toml")?;
        self.make_directory()?;
        let writing = self.directory.join(WRITING);
        let lock = open(&writing)?;
        lock.lock().map_err(|error| disk(&writing, &error))?;
        let before = read(&path)?;
        let after = AgentStanding::after(before.clone(), report);
        match after {
            Some(after) if Some(&after) != before.as_ref() => replace(&path, &after),
            _ => Ok(()),
        }
    }

    /// What is known of the agent of `session`.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when it cannot be read.
    pub fn read(&self, session: &SessionId) -> Result<Option<AgentStanding>, AgentFilesError> {
        read(&self.file(session, "toml")?)
    }

    /// Says that the agent of `session` runs, until what this returns is dropped.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError::AgentRuns`] when one does, and for the moment in which somebody [looks](Self::is_running).
    pub fn run(&self, session: &SessionId) -> Result<AgentRuns, AgentFilesError> {
        let path = self.file(session, "running")?;
        self.make_directory()?;
        let lock = open(&path)?;
        match lock.try_lock() {
            Ok(()) => Ok(AgentRuns { _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(AgentFilesError::AgentRuns),
            Err(TryLockError::Error(error)) => Err(disk(&path, &error)),
        }
    }

    /// Whether the agent of `session` runs.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when that cannot be told.
    pub fn is_running(&self, session: &SessionId) -> Result<bool, AgentFilesError> {
        let path = self.file(session, "running")?;
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(disk(&path, &error)),
        };
        match file.try_lock_shared() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(disk(&path, &error)),
        }
    }

    /// Removes the files of every session that is none of `sessions`, but of one whose agent runs.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when the directory cannot be read or a file stays.
    pub fn keep_only(&self, sessions: &BTreeSet<SessionId>) -> Result<(), AgentFilesError> {
        let entries = match std::fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(disk(&self.directory, &error)),
        };
        for entry in entries {
            let path = entry.map_err(|error| disk(&self.directory, &error))?.path();
            let is_of_a_session = path
                .extension()
                .is_some_and(|it| it == "toml" || it == "running");
            let Some(id) = path.file_stem().and_then(|it| it.to_str()) else {
                continue;
            };
            let id = SessionId::from(id);
            if !is_of_a_session || sessions.contains(&id) || self.is_running(&id)? {
                continue;
            }
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    return Err(disk(&path, &error));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The file of `session` that ends in `extension`. An ID comes from an environment or a socket, and names no other
    /// directory.
    fn file(&self, session: &SessionId, extension: &str) -> Result<PathBuf, AgentFilesError> {
        let id = session.as_str();
        let is_plain = |it: char| it.is_ascii_alphanumeric() || it == '-' || it == '_';
        if id.is_empty() || !id.chars().all(is_plain) {
            return Err(AgentFilesError::NoSessionId {
                id: session.clone(),
            });
        }
        Ok(self.directory.join(format!("{id}.{extension}")))
    }

    fn make_directory(&self) -> Result<(), AgentFilesError> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.directory)
            .map_err(|error| disk(&self.directory, &error))
    }
}

fn disk(path: &Path, error: &std::io::Error) -> AgentFilesError {
    AgentFilesError::Disk {
        path: path.display().to_string(),
        reason: error.to_string(),
    }
}

fn open(path: &Path) -> Result<File, AgentFilesError> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map_err(|error| disk(path, &error))
}

/// What is known in the file at `path`. A file of another komrade that cannot be read says nothing.
fn read(path: &Path) -> Result<Option<AgentStanding>, AgentFilesError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(toml::from_str::<Written>(&text).ok().map(Into::into)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(disk(path, &error)),
    }
}

/// Puts `standing` in place of the file at `path`, which nobody ever sees half written.
fn replace(path: &Path, standing: &AgentStanding) -> Result<(), AgentFilesError> {
    let failed = |reason: String| AgentFilesError::Disk {
        path: path.display().to_string(),
        reason,
    };
    let text =
        toml::to_string(&Written::from(standing)).map_err(|error| failed(error.to_string()))?;
    let next = path.with_extension("next");
    let written = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&next)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .and_then(|()| std::fs::rename(&next, path));
    written.map_err(|error| disk(path, &error))
}

/// An [`AgentStanding`] as it is written.
#[derive(Serialize, Deserialize)]
struct Written {
    cli: WrittenCli,
    started_at: DateTime<Utc>,
    heard_at: DateTime<Utc>,
    last_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<WrittenStatus>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    blocked: BTreeMap<String, WrittenHelper>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum WrittenCli {
    Claude,
}

#[derive(Serialize, Deserialize)]
struct WrittenStatus {
    #[serde(flatten)]
    state: WrittenState,
    since: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
enum WrittenState {
    Idle,
    Working,
    Done,
    Blocked {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<WrittenOn>,
    },
    Error,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum WrittenOn {
    Permission,
    Question,
    Auth,
}

#[derive(Serialize, Deserialize)]
struct WrittenHelper {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on: Option<WrittenOn>,
    since: DateTime<Utc>,
}

impl From<&AgentStanding> for Written {
    fn from(standing: &AgentStanding) -> Self {
        Self {
            cli: match standing.cli {
                AgentCli::Claude => WrittenCli::Claude,
            },
            started_at: standing.started_at,
            heard_at: standing.heard_at,
            last_at: standing.last_at,
            ended_at: standing.ended_at,
            own: standing.own.map(|own| WrittenStatus {
                state: match own.state {
                    AgentState::Idle => WrittenState::Idle,
                    AgentState::Working => WrittenState::Working,
                    AgentState::Done => WrittenState::Done,
                    AgentState::Blocked { on } => WrittenState::Blocked { on: on.map(on_to) },
                    AgentState::Error => WrittenState::Error,
                },
                since: own.since,
            }),
            blocked: standing
                .blocked
                .iter()
                .map(|(id, helper)| {
                    let written = WrittenHelper {
                        on: helper.on.map(on_to),
                        since: helper.since,
                    };
                    (id.clone(), written)
                })
                .collect(),
        }
    }
}

impl From<Written> for AgentStanding {
    fn from(written: Written) -> Self {
        Self {
            cli: match written.cli {
                WrittenCli::Claude => AgentCli::Claude,
            },
            started_at: written.started_at,
            heard_at: written.heard_at,
            last_at: written.last_at,
            ended_at: written.ended_at,
            own: written.own.map(|own| AgentStatus {
                state: match own.state {
                    WrittenState::Idle => AgentState::Idle,
                    WrittenState::Working => AgentState::Working,
                    WrittenState::Done => AgentState::Done,
                    WrittenState::Blocked { on } => AgentState::Blocked {
                        on: on.map(on_from),
                    },
                    WrittenState::Error => AgentState::Error,
                },
                since: own.since,
            }),
            blocked: written
                .blocked
                .into_iter()
                .map(|(id, helper)| {
                    let read = HelperBlocked {
                        on: helper.on.map(on_from),
                        since: helper.since,
                    };
                    (id, read)
                })
                .collect(),
        }
    }
}

fn on_to(on: BlockedOn) -> WrittenOn {
    match on {
        BlockedOn::Permission => WrittenOn::Permission,
        BlockedOn::Question => WrittenOn::Question,
        BlockedOn::Auth => WrittenOn::Auth,
    }
}

fn on_from(on: WrittenOn) -> BlockedOn {
    match on {
        WrittenOn::Permission => BlockedOn::Permission,
        WrittenOn::Question => BlockedOn::Question,
        WrittenOn::Auth => BlockedOn::Auth,
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use komrade_agents::AgentEvent;

    use super::*;

    fn id() -> SessionId {
        SessionId::from("a1b2c3d4")
    }

    fn report(second: i64, event: AgentEvent) -> AgentReport {
        AgentReport {
            cli: AgentCli::Claude,
            at: DateTime::from_timestamp(second, 123_456_789).unwrap(),
            event,
        }
    }

    fn became(state: AgentState, helper: Option<&str>) -> AgentEvent {
        AgentEvent::Became {
            state,
            helper: helper.map(ToOwned::to_owned),
        }
    }

    #[test]
    fn what_was_taken_is_read_again_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path().join("agents"));
        let on_permission = AgentState::Blocked {
            on: Some(BlockedOn::Permission),
        };
        let mut known = None;
        for (second, event) in [
            (1, AgentEvent::Started),
            (2, became(AgentState::Working, None)),
            (3, became(on_permission, Some("a7"))),
            (4, became(AgentState::Blocked { on: None }, None)),
            (5, became(AgentState::Done, None)),
            (6, AgentEvent::Ended),
        ] {
            let report = report(second, event);
            known = AgentStanding::after(known, report.clone());
            files.take(&id(), report).unwrap();
            assert_eq!(files.read(&id()).unwrap(), known);
        }
    }

    #[test]
    fn only_i_can_read_a_file_and_no_other_is_left_next_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path().join("agents"));
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();

        let mode = |path: &str| {
            let path = dir.path().join(path);
            path.metadata().unwrap().permissions().mode() & 0o777
        };
        assert_eq!(mode("agents"), 0o700);
        assert_eq!(mode("agents/a1b2c3d4.toml"), 0o600);
        assert!(!dir.path().join("agents/a1b2c3d4.next").exists());
    }

    #[test]
    fn an_agent_runs_while_whoever_started_it_says_so_and_no_other_starts_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        assert_eq!(files.is_running(&id()), Ok(false));

        let runs = files.run(&id()).unwrap();
        assert_eq!(files.is_running(&id()), Ok(true));
        assert_eq!(files.run(&id()).unwrap_err(), AgentFilesError::AgentRuns);

        drop(runs);
        assert_eq!(files.is_running(&id()), Ok(false));
    }

    #[test]
    fn the_files_of_a_session_go_with_it_once_its_agent_ended() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let other = SessionId::from("e5f6a7b8");
        for session in [&id(), &other] {
            files.take(session, report(1, AgentEvent::Started)).unwrap();
        }
        let runs = files.run(&id()).unwrap();

        files.keep_only(&BTreeSet::from([other.clone()])).unwrap();
        assert!(files.read(&id()).unwrap().is_some());

        drop(runs);
        files.keep_only(&BTreeSet::from([other.clone()])).unwrap();
        assert_eq!(files.read(&id()), Ok(None));
        assert!(!dir.path().join("a1b2c3d4.running").exists());
        assert!(files.read(&other).unwrap().is_some());
    }

    #[test]
    fn an_id_names_no_file_elsewhere_and_a_file_that_cannot_be_read_says_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        for id in ["../a1b2c3d4", "", "a/b", "."] {
            let id = SessionId::from(id);
            assert_eq!(files.read(&id), Err(AgentFilesError::NoSessionId { id }));
        }
        std::fs::write(dir.path().join("a1b2c3d4.toml"), "cli = 3").unwrap();
        assert_eq!(files.read(&id()), Ok(None));
    }
}
