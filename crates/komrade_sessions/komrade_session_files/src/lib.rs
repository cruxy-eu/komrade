//! The records of the sessions of a machine on disk: one TOML file for each session, `<id>.toml`, in the
//! directory `sessions` of komrade's data directory.
//!
//! [`SessionFiles`] fills [`SessionStore`] of `komrade_session`. It reads the files of the registry that
//! komrade kept before the sessions had a core, as they are, and writes them in the same form, so that no session
//! is lost and an older komrade reads what this one wrote. What it writes is the module [`kept`].

mod kept;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use komrade_kernel::SessionId;
use komrade_session::{Session, SessionStore, SessionStoreError};

/// The records of the sessions, one file for each in one directory.
#[derive(Debug, Clone)]
pub struct SessionFiles {
    dir: PathBuf,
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
        Ok(Self { dir })
    }

    /// Where the records are.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file_of(&self, id: &SessionId) -> PathBuf {
        self.dir.join(format!("{id}.toml"))
    }

    fn read(path: &Path) -> Result<Session, String> {
        let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
        kept::read(&text).map_err(|error| error.to_string())
    }
}

impl SessionStore for SessionFiles {
    async fn load(&self) -> Result<Vec<Session>, SessionStoreError> {
        let entries = fs::read_dir(&self.dir).map_err(|error| SessionStoreError {
            reason: format!("`{}`: {error}", self.dir.display()),
        })?;
        let mut sessions: Vec<Session> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "toml"))
            .filter_map(|path| match Self::read(&path) {
                Ok(session) => Some(session),
                Err(reason) => {
                    tracing::warn!(path = %path.display(), %reason, "a session that cannot be read is left out");
                    None
                }
            })
            .collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.created_at));
        Ok(sessions)
    }

    async fn save(&self, session: &Session) -> Result<(), SessionStoreError> {
        let path = self.file_of(&session.id);
        let text = kept::write(session).map_err(|error| SessionStoreError {
            reason: error.to_string(),
        })?;
        fs::write(&path, text).map_err(|error| SessionStoreError {
            reason: format!("`{}`: {error}", path.display()),
        })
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

        fn new() -> Self {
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

    #[test]
    fn a_directory_that_cannot_be_made_is_said() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("taken");
        fs::write(&file, "").unwrap();

        let error = SessionFiles::open(file.join("sessions")).unwrap_err();

        assert_eq!(error.dir, file.join("sessions"));
    }
}
