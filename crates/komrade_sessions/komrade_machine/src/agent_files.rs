//! What the hooks of an agent leave on disk, so that a daemon that did not hear them knows what the agent does.
//!
//! For each session with an agent there are three files in one directory, which only I can read:
//!
//! | File | Is |
//! |---|---|
//! | `<id>.toml` | What is known of the agent, an [`AgentStanding`], without anything that was said: which conversation it was in is an ID. It is replaced whole. |
//! | `<id>.dialogs` | The dialogs in which the agent asks me something, with what it asks and what I answered there, as whoever leaves it writes it. A daemon that did not hear it reads it as it starts, and so does the hook that waits next to a dialog. |
//! | `<id>.running` | Empty. Whoever watches the agent holds a lock on it while the agent runs, which the system lets go of however that process ends. |
//!
//! It is no state that komrade keeps: it lies in the runtime directory, goes with its session, and says nothing once
//! something later was heard. The dialogs alone may outlive the session, until whoever keeps what was answered there has it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use chrono::{DateTime, Utc};
use komrade_agent_status::{
    AgentReport, AgentRun, AgentStanding, AgentStatus, Asked, Conversation, HelperBlocked,
    HelperStanding, Interrupted, Moment,
};
use komrade_agents::{AgentCli, AgentState, BlockedOn, ConversationId};
use komrade_kernel::SessionId;
use rustix::time::{ClockId, clock_gettime};
use serde::de::DeserializeOwned;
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
    /// None once another process holds it.
    lock: Option<File>,
}

impl AgentRuns {
    /// Hands this to another process, as its standard input. The agent runs until that process is gone.
    pub fn into_input(mut self) -> Stdio {
        self.lock.take().map_or_else(Stdio::null, Stdio::from)
    }
}

impl Drop for AgentRuns {
    /// Closing the file would not do: a process that this one is just starting has a copy of it until it runs its own
    /// program, and the lock would be held for as long.
    fn drop(&mut self) {
        if let Some(lock) = &self.lock {
            let _ = lock.unlock();
        }
    }
}

/// Now, on this machine.
pub fn now() -> Moment {
    let since = clock_gettime(ClockId::Monotonic);
    let micros = since.tv_sec * 1_000_000 + since.tv_nsec / 1_000;
    Moment {
        at: Utc::now(),
        order: u64::try_from(micros).unwrap_or_default(),
    }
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
    /// [`AgentFilesError`] when it was not written. Nothing is left then, rather than what is not so any more.
    pub fn take(&self, session: &SessionId, report: AgentReport) -> Result<(), AgentFilesError> {
        self.change(session, |before| AgentStanding::after(before, report))
    }

    /// Takes that I look at `session` at `now`.
    ///
    /// # Errors
    ///
    /// The same as of [`take`](Self::take).
    pub fn look(&self, session: &SessionId, now: Moment) -> Result<(), AgentFilesError> {
        if self.read(session)?.is_none() {
            return Ok(());
        }
        self.change(session, |mut standing| {
            if let Some(standing) = &mut standing {
                standing.look(now);
            }
            standing
        })
    }

    fn change(
        &self,
        session: &SessionId,
        change: impl FnOnce(Option<AgentStanding>) -> Option<AgentStanding>,
    ) -> Result<(), AgentFilesError> {
        let path = self.file(session, "toml")?;
        let _lock = self.writing()?;
        let before = read(&path)?;
        match change(before.clone()) {
            Some(after) if Some(&after) != before.as_ref() => replace_standing(&path, &after)
                .inspect_err(|_| {
                    let _ = std::fs::remove_file(&path);
                }),
            _ => Ok(()),
        }
    }

    /// Nobody else replaces a file until what this returns is dropped.
    fn writing(&self) -> Result<File, AgentFilesError> {
        self.make_directory()?;
        let writing = self.directory.join(WRITING);
        let lock = open(&writing)?;
        lock.lock().map_err(|error| disk(&writing, &error))?;
        Ok(lock)
    }

    /// What is known of the agent of `session`.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when it cannot be read.
    pub fn read(&self, session: &SessionId) -> Result<Option<AgentStanding>, AgentFilesError> {
        read(&self.file(session, "toml")?)
    }

    /// What was left of the dialogs in which the agent of `session` asks me something.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when that cannot be read, also because another komrade wrote it in its own way.
    pub fn dialogs<T: DeserializeOwned>(
        &self,
        session: &SessionId,
    ) -> Result<Vec<T>, AgentFilesError> {
        let path = self.file(session, "dialogs")?;
        match std::fs::read_to_string(&path) {
            // The error of the library may repeat what is asked.
            Ok(text) => serde_json::from_str(&text).map_err(|_| AgentFilesError::Disk {
                path: path.display().to_string(),
                reason: "it holds no dialogs that this komrade can read".to_owned(),
            }),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(disk(&path, &error)),
        }
    }

    /// Leaves what `change` makes of [the dialogs](Self::dialogs). Those that cannot be read are written over,
    /// and the file is gone when none is left.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when it was not written. What was there before stays then.
    pub fn change_dialogs<T: Serialize + DeserializeOwned>(
        &self,
        session: &SessionId,
        change: impl FnOnce(Vec<T>) -> Vec<T>,
    ) -> Result<(), AgentFilesError> {
        let path = self.file(session, "dialogs")?;
        let _lock = self.writing()?;
        let after = change(self.dialogs(session).unwrap_or_default());
        if after.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != ErrorKind::NotFound => Err(disk(&path, &error)),
                _ => Ok(()),
            };
        }
        let text = serde_json::to_string(&after).map_err(|_| AgentFilesError::Disk {
            path: path.display().to_string(),
            reason: "the dialogs cannot be written as JSON".to_owned(),
        })?;
        replace(&path, &text)
    }

    /// Every session of which something is known.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when the directory cannot be read.
    pub fn sessions(&self) -> Result<Vec<SessionId>, AgentFilesError> {
        self.sessions_with("toml")
    }

    /// Every session of which [dialogs](Self::dialogs) are left, also one that ended.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when the directory cannot be read.
    pub fn sessions_with_dialogs(&self) -> Result<Vec<SessionId>, AgentFilesError> {
        self.sessions_with("dialogs")
    }

    fn sessions_with(&self, extension: &str) -> Result<Vec<SessionId>, AgentFilesError> {
        let entries = match std::fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(disk(&self.directory, &error)),
        };
        let mut sessions = Vec::new();
        for entry in entries {
            let path = entry.map_err(|error| disk(&self.directory, &error))?.path();
            if path.extension().is_some_and(|it| it == extension)
                && let Some(id) = path.file_stem().and_then(|it| it.to_str())
            {
                sessions.push(SessionId::from(id));
            }
        }
        Ok(sessions)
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
            Ok(()) => Ok(AgentRuns { lock: Some(lock) }),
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
            Ok(()) => {
                // As when an agent ends: a process that is just being started would keep the next agent out.
                let _ = file.unlock();
                Ok(false)
            }
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(disk(&path, &error)),
        }
    }

    /// Removes the files of every session that is none of `sessions`, but of one whose agent runs. Its
    /// [dialogs](Self::dialogs) stay: they may have an answer that nobody has kept yet.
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

fn replace_standing(path: &Path, standing: &AgentStanding) -> Result<(), AgentFilesError> {
    let failed = |reason: String| AgentFilesError::Disk {
        path: path.display().to_string(),
        reason,
    };
    let text =
        toml::to_string(&Written::from(standing)).map_err(|error| failed(error.to_string()))?;
    replace(path, &text)
}

/// Puts `text` in place of the file at `path`, which nobody ever sees half written.
fn replace(path: &Path, text: &str) -> Result<(), AgentFilesError> {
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
    run: String,
    heard: u64,
    alone: u64,
    #[serde(default)]
    rested: u64,
    #[serde(default)]
    went_on: u64,
    last: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    process: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<WrittenStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asked: Option<WrittenAsked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    interrupted: Option<WrittenInterrupted>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    helpers: BTreeMap<String, WrittenHelper>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    in_doubt: BTreeMap<String, WrittenHelper>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    conversation: Option<WrittenConversation>,
}

#[derive(Serialize, Deserialize)]
struct WrittenConversation {
    cli: WrittenCli,
    id: String,
    named: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum WrittenCli {
    Claude,
}

#[derive(Serialize, Deserialize)]
struct WrittenAsked {
    order: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<WrittenStatus>,
}

#[derive(Serialize, Deserialize)]
struct WrittenInterrupted {
    order: u64,
    after: u64,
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
    heard: u64,
    #[serde(default)]
    works: bool,
    #[serde(default)]
    went_on: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blocked: Option<WrittenBlocked>,
}

#[derive(Serialize, Deserialize)]
struct WrittenBlocked {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on: Option<WrittenOn>,
    since: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asked: Option<u64>,
}

impl From<AgentStatus> for WrittenStatus {
    fn from(status: AgentStatus) -> Self {
        Self {
            state: match status.state {
                AgentState::Idle => WrittenState::Idle,
                AgentState::Working => WrittenState::Working,
                AgentState::Done => WrittenState::Done,
                AgentState::Blocked { on } => WrittenState::Blocked { on: on.map(on_to) },
                AgentState::Error => WrittenState::Error,
            },
            since: status.since,
        }
    }
}

impl From<WrittenStatus> for AgentStatus {
    fn from(written: WrittenStatus) -> Self {
        Self {
            state: match written.state {
                WrittenState::Idle => AgentState::Idle,
                WrittenState::Working => AgentState::Working,
                WrittenState::Done => AgentState::Done,
                WrittenState::Blocked { on } => AgentState::Blocked {
                    on: on.map(on_from),
                },
                WrittenState::Error => AgentState::Error,
            },
            since: written.since,
        }
    }
}

fn helpers_to(helpers: &BTreeMap<String, HelperStanding>) -> BTreeMap<String, WrittenHelper> {
    let one = |helper: &HelperStanding| WrittenHelper {
        heard: helper.heard,
        works: helper.works,
        went_on: helper.went_on,
        blocked: helper.blocked.map(|blocked| WrittenBlocked {
            on: blocked.on.map(on_to),
            since: blocked.since,
            asked: blocked.asked,
        }),
    };
    let all = helpers.iter();
    all.map(|(id, helper)| (id.clone(), one(helper))).collect()
}

fn helpers_from(written: BTreeMap<String, WrittenHelper>) -> BTreeMap<String, HelperStanding> {
    let one = |helper: WrittenHelper| HelperStanding {
        heard: helper.heard,
        works: helper.works,
        went_on: helper.went_on,
        blocked: helper.blocked.map(|blocked| HelperBlocked {
            on: blocked.on.map(on_from),
            since: blocked.since,
            asked: blocked.asked,
        }),
    };
    let all = written.into_iter();
    all.map(|(id, helper)| (id, one(helper))).collect()
}

impl From<&AgentStanding> for Written {
    fn from(standing: &AgentStanding) -> Self {
        Self {
            cli: cli_to(standing.cli),
            run: standing.run.as_str().to_owned(),
            process: standing.process,
            heard: standing.heard,
            alone: standing.alone,
            rested: standing.rested,
            went_on: standing.went_on,
            last: standing.last,
            ended: standing.ended,
            own: standing.own.map(Into::into),
            asked: standing.asked.map(|asked| WrittenAsked {
                order: asked.order,
                before: asked.before.map(Into::into),
            }),
            interrupted: standing.interrupted.map(|it| WrittenInterrupted {
                order: it.order,
                after: it.after,
            }),
            helpers: helpers_to(&standing.helpers),
            in_doubt: helpers_to(&standing.in_doubt),
            conversation: standing
                .conversation
                .as_ref()
                .map(|conversation| WrittenConversation {
                    cli: cli_to(conversation.cli),
                    id: conversation.id.as_str().to_owned(),
                    named: standing.conversed,
                }),
        }
    }
}

impl From<Written> for AgentStanding {
    fn from(written: Written) -> Self {
        let conversed = written.conversation.as_ref().map_or(0, |it| it.named);
        let conversation = written.conversation.and_then(|it| {
            Some(Conversation {
                cli: cli_from(it.cli),
                id: ConversationId::new(&it.id).ok()?,
            })
        });
        Self {
            conversation,
            conversed,
            cli: cli_from(written.cli),
            run: AgentRun::new(written.run),
            process: written.process,
            heard: written.heard,
            alone: written.alone,
            rested: written.rested,
            went_on: written.went_on,
            last: written.last,
            ended: written.ended,
            own: written.own.map(Into::into),
            asked: written.asked.map(|asked| Asked {
                order: asked.order,
                before: asked.before.map(Into::into),
            }),
            interrupted: written.interrupted.map(|it| Interrupted {
                order: it.order,
                after: it.after,
            }),
            helpers: helpers_from(written.helpers),
            in_doubt: helpers_from(written.in_doubt),
        }
    }
}

fn cli_to(cli: AgentCli) -> WrittenCli {
    match cli {
        AgentCli::Claude => WrittenCli::Claude,
    }
}

fn cli_from(cli: WrittenCli) -> AgentCli {
    match cli {
        WrittenCli::Claude => AgentCli::Claude,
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

    use komrade_agents::{AgentEvent, Speaker};

    use super::*;

    fn id() -> SessionId {
        SessionId::from("a1b2c3d4")
    }

    fn report(second: u32, event: AgentEvent) -> AgentReport {
        AgentReport {
            cli: AgentCli::Claude,
            run: AgentRun::new("one"),
            process: Some(100),
            moment: Moment {
                at: DateTime::from_timestamp(second.into(), 123_456_789).unwrap(),
                order: second.into(),
            },
            conversation: ConversationId::new(&format!("c{second}")).ok(),
            event,
        }
    }

    fn became(state: AgentState, who: Speaker) -> AgentEvent {
        AgentEvent::Became { state, who }
    }

    #[test]
    fn a_later_moment_has_a_later_order() {
        let first = now();
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert!(now().order > first.order);
    }

    #[test]
    fn dialogs_are_there_until_they_are_taken_out_and_only_i_can_read_them() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let left = |session: &SessionId| files.dialogs::<String>(session).unwrap();
        assert_eq!(left(&id()), Vec::<String>::new());
        for text in ["Which colour?", "Which size?"] {
            let change = |before: Vec<String>| before.into_iter().chain([text.into()]).collect();
            files.change_dialogs(&id(), change).unwrap();
        }
        let other = SessionId::from("e5f6a7b8");
        assert_eq!(left(&id()), ["Which colour?", "Which size?"]);
        assert_eq!(left(&other), Vec::<String>::new());
        let path = dir.path().join("a1b2c3d4.dialogs");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        files.keep_only(&BTreeSet::from([other])).unwrap();
        assert_eq!(left(&id()).len(), 2, "an answer may outlive its session");
        assert_eq!(files.sessions_with_dialogs().unwrap(), [id()]);
        files
            .change_dialogs(&id(), |_: Vec<String>| Vec::new())
            .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn dialogs_that_cannot_be_read_are_not_taken_for_none_and_are_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        std::fs::write(dir.path().join("a1b2c3d4.dialogs"), "SECRET").unwrap();
        let error = files.dialogs::<String>(&id()).unwrap_err();
        assert!(!format!("{error} {error:?}").contains("SECRET"));
        let one = |_: Vec<String>| vec!["Which colour?".to_owned()];
        files.change_dialogs(&id(), one).unwrap();
        assert_eq!(files.dialogs::<String>(&id()).unwrap(), ["Which colour?"]);
    }

    #[test]
    fn it_runs_while_another_process_holds_it() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let runs = files.run(&id()).unwrap();
        let mut other = std::process::Command::new("sleep")
            .arg("60")
            .stdin(runs.into_input())
            .spawn()
            .unwrap();
        assert_eq!(files.is_running(&id()), Ok(true));

        other.kill().unwrap();
        other.wait().unwrap();
        assert_eq!(files.is_running(&id()), Ok(false));
    }

    #[test]
    fn what_was_taken_is_read_again_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path().join("agents"));
        let on_permission = AgentState::Blocked {
            on: Some(BlockedOn::Permission),
        };
        let helper = || Speaker::Helper {
            id: "a7".to_owned(),
        };
        let mut known = None;
        for (second, event) in [
            (1, AgentEvent::Started),
            (2, became(AgentState::Working, Speaker::Agent)),
            (3, became(on_permission, helper())),
            (4, became(AgentState::Blocked { on: None }, Speaker::Agent)),
            // The helper that waits is in doubt then.
            (5, became(AgentState::Idle, Speaker::AgentAlone)),
            (6, became(AgentState::Working, helper())),
            (7, became(on_permission, Speaker::Agent)),
            (8, became(AgentState::Done, Speaker::Agent)),
            (9, AgentEvent::Ended),
        ] {
            let report = report(second, event);
            known = AgentStanding::after(known, report.clone());
            files.take(&id(), report).unwrap();
            assert_eq!(files.read(&id()).unwrap(), known);
        }
        assert!(known.unwrap().status().is_some());
        files.look(&id(), now()).unwrap();
        assert_eq!(files.read(&id()).unwrap().unwrap().status(), None);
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
    fn it_runs_no_more_once_let_go_although_a_process_being_started_has_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let runs = files.run(&id()).unwrap();
        let copy = runs.lock.as_ref().unwrap().try_clone().unwrap();

        drop(runs);
        assert_eq!(files.is_running(&id()), Ok(false));
        assert!(files.run(&id()).is_ok());
        drop(copy);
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
