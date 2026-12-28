//! The records of the sessions of a machine on disk: one TOML file for each session, `<id>.toml`, in the
//! directory `sessions` of komrade's data directory.
//!
//! A daemon keeps its sessions in its archive now, and takes over what is here once: see [`read_left_in`].
//!
//! [`SessionFiles`] fills [`SessionStore`] of `komrade_session`. It reads the files of the registry that
//! komrade kept before the sessions had a core, as they are, and writes them in the same form, so that no session
//! is lost and an older komrade reads what this one wrote. What it writes is the module [`kept`].
//!
//! Other processes write the files too, so [`SessionFiles`] looks at the directory for each load. It reads a file
//! again only when its modification time or its length is another one.

mod kept;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use komrade_kernel::{SessionId, SessionName};
use komrade_session::{Place, Session, SessionStore, SessionStoreError};

/// The records of the sessions, one file for each in one directory. A clone shares what was read.
#[derive(Debug, Clone)]
pub struct SessionFiles {
    dir: PathBuf,
    read: Arc<Mutex<BTreeMap<PathBuf, ReadFile>>>,
}

/// What is known of a file.
#[derive(Debug, Clone, Default)]
struct ReadFile {
    /// The session it held when it was last read, and the version that was.
    read: Option<(Version, Session)>,
    /// Why it cannot be read now.
    problem: Option<Problem>,
}

/// Why a version of a file cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Problem {
    /// `None` when not even that is known.
    version: Option<Version>,
    reason: String,
}

impl ReadFile {
    /// What keeps the file from being read, when it did not already keep `before` from it: it is said once, and not
    /// each time that someone looks.
    fn new_problem(&self, before: &ReadFile) -> Option<&Problem> {
        self.problem
            .as_ref()
            .filter(|problem| before.problem.as_ref() != Some(problem))
    }
}

/// What tells one version of a file from the next, without reading it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Version {
    modified: SystemTime,
    length: u64,
}

impl Version {
    fn of(path: &Path) -> std::io::Result<Self> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            modified: metadata.modified()?,
            length: metadata.len(),
        })
    }
}

/// Why the directory of the records could not be opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the directory of the sessions `{}` could not be made: {reason}", dir.display())]
pub struct OpenSessionFilesError {
    pub dir: PathBuf,
    pub reason: String,
}

impl SessionFiles {
    /// The records in `dir`, which is made when it is not there.
    pub fn open(dir: PathBuf) -> Result<Self, OpenSessionFilesError> {
        fs::create_dir_all(&dir).map_err(|error| OpenSessionFilesError {
            dir: dir.clone(),
            reason: error.to_string(),
        })?;
        Ok(Self {
            dir,
            read: Arc::default(),
        })
    }

    /// Where the records are.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file_of(&self, id: &SessionId) -> PathBuf {
        self.dir.join(format!("{id}.toml"))
    }

    /// The file at `path` as it is now, with the session that it last held when it cannot be read: another process
    /// may be writing it. `None` when it is gone.
    fn current(path: &Path, last: ReadFile) -> Option<ReadFile> {
        // The version is taken before the text, so a write in between makes the next load read again.
        let (version, read) = match Version::of(path) {
            Ok(version) => match &last.read {
                Some((held, _)) if *held == version => {
                    return Some(ReadFile {
                        problem: None,
                        ..last
                    });
                }
                _ => (
                    Some(version),
                    Self::read(path).map(|session| (version, session)),
                ),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => return None,
            Err(error) => (None, Err(error.to_string())),
        };
        Some(match read {
            Ok(read) => ReadFile {
                read: Some(read),
                problem: None,
            },
            Err(reason) => ReadFile {
                read: last.read,
                problem: Some(Problem { version, reason }),
            },
        })
    }

    fn read(path: &Path) -> Result<Session, String> {
        let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
        kept::read(&text).map_err(|error| error.to_string())
    }
}

/// What a komrade of before the archive left of its sessions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftSessions {
    /// The newest first.
    pub sessions: Vec<Session>,
    pub unread: Vec<UnreadFile>,
}

/// A file that is no session that this build reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadFile {
    pub path: PathBuf,
    pub reason: String,
}

/// How long a file that is no session is left alone before it is read once more. `v0.1.0` writes a record straight into
/// its file, so whoever reads it at that moment finds it empty or cut off.
const READ_AGAIN_AFTER: Duration = Duration::from_millis(200);

/// Reads the sessions in the files in `dir`, for the archive to take over. It writes nothing and makes nothing: where
/// there is no such directory, there are no sessions.
///
/// Nothing keeps the commands of an older komrade from writing the files meanwhile. When some file is no session, it
/// waits a moment, blocking, and reads that file once more.
///
/// # Errors
///
/// When the directory cannot be listed whole, or a file in it cannot be read: then nobody knows which sessions there
/// are. The reason names it.
pub fn read_left_in(dir: &Path) -> Result<LeftSessions, SessionStoreError> {
    read_left_twice(dir, || std::thread::sleep(READ_AGAIN_AFTER))
}

fn read_left_twice(dir: &Path, wait: impl FnOnce()) -> Result<LeftSessions, SessionStoreError> {
    let mut left = LeftSessions::default();
    let unread = left.add(files_left_in(dir)?)?;
    if !unread.is_empty() {
        wait();
        left.unread = left.add(unread.into_iter().map(|file| file.path).collect())?;
    }
    left.sessions
        .sort_by_key(|session| std::cmp::Reverse(session.created_at));
    left.unread.sort_by(|one, other| one.path.cmp(&other.path));
    Ok(left)
}

impl LeftSessions {
    /// Adds the session in each of `paths`, and hands back the files that are none.
    fn add(&mut self, paths: Vec<PathBuf>) -> Result<Vec<UnreadFile>, SessionStoreError> {
        let mut unread = Vec::new();
        for path in paths {
            let Some(bytes) = bytes_of(&path)? else {
                continue;
            };
            let read = String::from_utf8(bytes)
                .map_err(|error| error.to_string())
                .and_then(|text| kept::read(&text).map_err(|error| error.to_string()));
            match read {
                Ok(session) => self.sessions.push(session),
                Err(reason) => unread.push(UnreadFile { path, reason }),
            }
        }
        Ok(unread)
    }
}

fn not_read(path: &Path, error: &std::io::Error) -> SessionStoreError {
    SessionStoreError {
        reason: format!("`{}`: {error}", path.display()),
    }
}

/// Whether there is nothing at `path`, not even a link that leads nowhere.
fn is_nothing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

/// The path of each record in `dir`.
fn files_left_in(dir: &Path) -> Result<Vec<PathBuf>, SessionStoreError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound && is_nothing(dir) => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(not_read(dir, &error)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.map_err(|error| not_read(dir, &error))?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "toml")
        {
            files.push(path);
        }
    }
    Ok(files)
}

/// What is in the file at `path`, or `None` when its session was ended since the directory was listed.
fn bytes_of(path: &Path) -> Result<Option<Vec<u8>>, SessionStoreError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound && is_nothing(path) => Ok(None),
        Err(error) => Err(not_read(path, &error)),
    }
}

/// Writes `text` to a new file next to `path`, to be renamed over it: when it cannot be written whole, as on a full
/// disk, what is at `path` stays. A file that is left behind is no `.toml`, so it is never read as a record.
fn write_beside(path: &Path, text: &str) -> std::io::Result<PathBuf> {
    static WRITTEN: AtomicU64 = AtomicU64::new(0);
    let nth = WRITTEN.fetch_add(1, Ordering::Relaxed);
    let beside = path.with_extension(format!("toml.{}-{nth}.tmp", std::process::id()));
    let written = fs::File::create(&beside).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    if let Err(error) = written {
        // It may not even have been made.
        let _ = fs::remove_file(&beside);
        return Err(error);
    }
    Ok(beside)
}

impl SessionStore for SessionFiles {
    async fn ids(&self) -> Result<BTreeSet<SessionId>, SessionStoreError> {
        let files = files_left_in(&self.dir)?;
        let names = files.iter().filter_map(|path| path.file_stem()?.to_str());
        Ok(names.map(SessionId::from).collect())
    }

    async fn load(&self) -> Result<Vec<Session>, SessionStoreError> {
        let entries = fs::read_dir(&self.dir).map_err(|error| SessionStoreError {
            reason: format!("`{}`: {error}", self.dir.display()),
        })?;
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        let now: BTreeMap<PathBuf, ReadFile> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "toml")
            })
            .filter_map(|path| {
                let last = read.get(&path).cloned().unwrap_or_default();
                let current = Self::current(&path, last.clone())?;
                if let Some(Problem { reason, .. }) = current.new_problem(&last) {
                    tracing::warn!(path = %path.display(), %reason, "a session could not be read");
                }
                Some((path, current))
            })
            .collect();
        let mut sessions: Vec<Session> = now
            .values()
            .filter_map(|file| file.read.as_ref())
            .map(|(_, session)| session.clone())
            .collect();
        *read = now;
        sessions.sort_by_key(|session| std::cmp::Reverse(session.created_at));
        Ok(sessions)
    }

    async fn save(&self, session: &Session) -> Result<(), SessionStoreError> {
        let path = self.file_of(&session.id);
        let text = kept::write(session).map_err(|error| SessionStoreError {
            reason: error.to_string(),
        })?;
        write_beside(&path, &text)
            .and_then(|beside| fs::rename(beside, &path))
            .map_err(|error| SessionStoreError {
                reason: format!("`{}`: {error}", path.display()),
            })
    }

    async fn save_place(
        &self,
        id: &SessionId,
        place: &Place,
        renamed: Option<&SessionName>,
    ) -> Result<(), SessionStoreError> {
        let path = self.file_of(id);
        let failed = |reason: String| SessionStoreError {
            reason: format!("`{}`: {reason}", path.display()),
        };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(failed(error.to_string())),
        };
        let session = kept::read(&text).map_err(|error| failed(error.to_string()))?;
        let text = kept::write(&Session {
            place: place.clone(),
            name: renamed.cloned().or(session.name),
            ..session
        })
        .map_err(|error| failed(error.to_string()))?;
        let beside = write_beside(&path, &text).map_err(|error| failed(error.to_string()))?;
        // Another process may have removed the record since, and it stays gone.
        let kept = if path.exists() {
            fs::rename(&beside, &path)
        } else {
            fs::remove_file(&beside)
        };
        kept.map_err(|error| failed(error.to_string()))
    }

    async fn remove(&self, id: &SessionId) -> Result<(), SessionStoreError> {
        let path = self.file_of(id);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(SessionStoreError {
                reason: format!("`{}`: {error}", path.display()),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_session_conformance::StoreUnderTest;

    struct Files {
        files: SessionFiles,
        _dir: tempfile::TempDir,
    }

    impl StoreUnderTest for Files {
        type Store = SessionFiles;

        async fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            Files {
                files: SessionFiles::open(dir.path().join("sessions")).unwrap(),
                _dir: dir,
            }
        }

        fn store(&self) -> &SessionFiles {
            &self.files
        }
    }

    #[tokio::test]
    async fn the_files_keep_the_contract_of_a_store() {
        komrade_session_conformance::check::<Files>().await;
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("broken.toml"), "id = ").unwrap();
        fs::write(dir.path().join("notes.txt"), "not a session").unwrap();
        let files = SessionFiles::open(dir.path().to_path_buf()).unwrap();

        assert_eq!(files.load().await.unwrap(), []);
    }

    fn written(dir: &Path, prompt: &str) -> PathBuf {
        let session = Session::builder()
            .id("abc123")
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .prompt(prompt)
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .build();
        let path = dir.join("abc123.toml");
        fs::write(&path, kept::write(&session).unwrap()).unwrap();
        path
    }

    async fn prompts(files: &SessionFiles) -> Vec<String> {
        let sessions = files.load().await.unwrap();
        sessions.into_iter().map(|session| session.prompt).collect()
    }

    #[tokio::test]
    async fn a_file_is_read_again_only_when_it_is_another_version() {
        let dir = tempfile::tempdir().unwrap();
        let files = SessionFiles::open(dir.path().to_path_buf()).unwrap();
        let path = written(dir.path(), "one");
        assert_eq!(prompts(&files).await, ["one"]);
        let version = Version::of(&path).unwrap();
        let set_modified = |modified| {
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(modified).unwrap();
        };

        written(dir.path(), "two");
        set_modified(version.modified);
        assert_eq!(prompts(&files).await, ["one"]);

        set_modified(version.modified + std::time::Duration::from_secs(1));
        assert_eq!(prompts(&files).await, ["two"]);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_for_once_keeps_its_session_and_one_that_is_gone_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let files = SessionFiles::open(dir.path().to_path_buf()).unwrap();
        let path = written(dir.path(), "one");
        assert_eq!(prompts(&files).await, ["one"]);

        fs::write(&path, "id = ").unwrap();
        assert_eq!(prompts(&files).await, ["one"]);

        fs::remove_file(&path).unwrap();
        assert!(prompts(&files).await.is_empty());
    }

    #[test]
    fn a_problem_is_said_once_for_each_version_of_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc123.toml");
        let look = |last: &ReadFile| SessionFiles::current(&path, last.clone()).unwrap();

        fs::write(&path, "id = ").unwrap();
        let first = look(&ReadFile::default());
        let again = look(&first);
        fs::write(&path, "another = ").unwrap();
        let rewritten = look(&again);

        assert!(first.new_problem(&ReadFile::default()).is_some());
        assert!(again.new_problem(&first).is_none());
        assert!(rewritten.new_problem(&again).is_some());
    }

    #[tokio::test]
    async fn a_file_of_the_registry_of_before_is_read_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("abc123.toml"),
            r#"
                id = "abc123"
                path = "/project/fix-bug"
                branch = "fix/api-bug"
                prompt = "fix the api bug"
                created_at = "2026-01-01T00:00:00Z"
                pty_socket = "/tmp/komrade/abc123.sock"
            "#,
        )
        .unwrap();
        let files = SessionFiles::open(dir.path().to_path_buf()).unwrap();

        let sessions = files.load().await.unwrap();

        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id.as_str(), "abc123");
        assert_eq!(sessions[0].terminal().as_str(), "fix-bug");
    }

    #[tokio::test]
    async fn a_second_store_over_the_same_directory_reads_what_the_first_kept() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session::builder()
            .id("abc123")
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .build();
        SessionFiles::open(dir.path().to_path_buf())
            .unwrap()
            .save(&session)
            .await
            .unwrap();

        let again = SessionFiles::open(dir.path().to_path_buf()).unwrap();

        assert_eq!(again.load().await.unwrap(), [session]);
    }

    #[tokio::test]
    async fn a_record_is_replaced_whole_and_a_half_written_one_is_not_read() {
        use std::io::Read;

        let dir = tempfile::tempdir().unwrap();
        let files = SessionFiles::open(dir.path().to_path_buf()).unwrap();
        let path = written(dir.path(), "one");
        let before = fs::read_to_string(&path).unwrap();
        let session = files.load().await.unwrap().remove(0);
        let place = Place::Workspace {
            workspace: "komrade/fix-inbox".parse().unwrap(),
        };
        // Whoever has the record open sees it as it was, so nothing was written into it.
        let read_on = |mut file: fs::File| {
            let mut text = String::new();
            file.read_to_string(&mut text).unwrap();
            text
        };

        let open = fs::File::open(&path).unwrap();
        files.save_place(&session.id, &place, None).await.unwrap();
        let after_place = read_on(open);
        let with_place = fs::read_to_string(&path).unwrap();
        let open = fs::File::open(&path).unwrap();
        files.save(&session).await.unwrap();
        let after_save = read_on(open);

        assert_eq!(after_place, before);
        assert_ne!(with_place, before);
        assert_eq!(after_save, with_place);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

        // komrade was killed between the two steps.
        write_beside(&path, &with_place).unwrap();
        let again = SessionFiles::open(dir.path().to_path_buf()).unwrap();
        assert_eq!(again.load().await.unwrap(), [session]);
    }

    #[test]
    fn what_was_left_is_read_with_the_files_that_are_no_session() {
        let dir = tempfile::tempdir().unwrap();
        written(dir.path(), "one");
        let broken = dir.path().join("broken.toml");
        fs::write(&broken, "id = ").unwrap();
        fs::write(dir.path().join("notes.txt"), "not a session").unwrap();

        let left = read_left_in(dir.path()).unwrap();

        let prompts: Vec<_> = left.sessions.iter().map(|it| it.prompt.as_str()).collect();
        let unread: Vec<_> = left.unread.iter().map(|file| &file.path).collect();
        assert_eq!(prompts, ["one"]);
        assert_eq!(unread, [&broken]);
    }

    #[test]
    fn a_file_that_is_being_written_is_read_once_more_and_one_that_is_removed_is_no_session() {
        let dir = tempfile::tempdir().unwrap();
        let (cut_off, ended) = (
            dir.path().join("abc123.toml"),
            dir.path().join("ended.toml"),
        );
        fs::write(&cut_off, "").unwrap();
        fs::write(&ended, "").unwrap();

        let left = read_left_twice(dir.path(), || {
            written(dir.path(), "one");
            fs::remove_file(&ended).unwrap();
        })
        .unwrap();

        assert_eq!(left.sessions.len(), 1);
        assert_eq!(left.unread, []);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_that_names_it() {
        for make in [
            |path: &Path| fs::create_dir(path).unwrap(),
            |path: &Path| std::os::unix::fs::symlink("nowhere", path).unwrap(),
        ] {
            let dir = tempfile::tempdir().unwrap();
            written(dir.path(), "one");
            let path = dir.path().join("broken.toml");
            make(&path);

            let error = read_left_in(dir.path()).unwrap_err();

            assert!(error.reason.contains("broken.toml"), "{error}");
        }
    }

    #[test]
    fn no_directory_leaves_no_session_and_is_not_made_and_a_link_that_leads_nowhere_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let (none, link) = (dir.path().join("sessions"), dir.path().join("link"));
        std::os::unix::fs::symlink(&none, &link).unwrap();

        assert_eq!(read_left_in(&none), Ok(LeftSessions::default()));
        assert!(!none.exists());
        assert!(read_left_in(&link).is_err());
    }

    #[test]
    fn a_directory_that_cannot_be_made_is_said() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("taken");
        fs::write(&file, "").unwrap();

        let error = SessionFiles::open(file.join("sessions")).unwrap_err();

        assert_eq!(error.dir, file.join("sessions"));
    }
}
