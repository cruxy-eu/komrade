//! The dialogs in which agents ask me something, as their hooks leave them on disk until somebody keeps them: with what is
//! asked, and what I answered there.
//!
//! There is a file for each session, `<id>.dialogs`, a list in JSON of what the feature that has such dialogs writes there.
//! Until it is kept it may be nowhere else, so unlike the [agent files](crate::agent_files) it lies in a directory that a
//! restart of the machine leaves alone, is on disk before the hook goes on, and stays when its session ends.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use komrade_kernel::SessionId;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::agent_files::{AgentFiles, AgentFilesError, Keeps, disk, replace};

/// The files in one directory, which only I can read. Every call waits for the disk.
#[derive(Debug, Clone)]
pub struct DialogFiles {
    /// They are named, locked and replaced as the others are.
    files: AgentFiles,
}

/// What is left of the dialogs of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftDialogs<T> {
    pub known: Vec<T>,
    /// How many there are besides, which another komrade wrote in its own way.
    pub unreadable: usize,
}

/// Each entry by itself, so that one that cannot be read costs no other.
struct Entries<T> {
    known: Vec<T>,
    unreadable: Vec<Value>,
}

impl<T: DeserializeOwned> Entries<T> {
    /// `None` when the file at `path` is no list.
    fn read(path: &Path) -> Result<Option<Self>, AgentFilesError> {
        let entries: Vec<Value> = match std::fs::read(path) {
            Ok(text) => match serde_json::from_slice(&text) {
                Ok(entries) => entries,
                Err(_) => return Ok(None),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(disk(path, &error)),
        };
        let (mut known, mut unreadable) = (Vec::new(), Vec::new());
        for entry in entries {
            match T::deserialize(&entry) {
                Ok(dialog) => known.push(dialog),
                Err(_) => unreadable.push(entry),
            }
        }
        Ok(Some(Self { known, unreadable }))
    }
}

impl DialogFiles {
    /// Those in `directory`, which is made when something is written.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            files: AgentFiles::new(directory),
        }
    }

    /// What is left of the dialogs in which the agent of `session` asks me something.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when that cannot be read.
    pub fn read<T: DeserializeOwned>(
        &self,
        session: &SessionId,
    ) -> Result<LeftDialogs<T>, AgentFilesError> {
        let path = self.file(session)?;
        let Some(Entries { known, unreadable }) = Entries::read(&path)? else {
            return Err(AgentFilesError::Disk {
                path: path.display().to_string(),
                reason: "it is no list of dialogs".to_owned(),
            });
        };
        Ok(LeftDialogs {
            known,
            unreadable: unreadable.len(),
        })
    }

    /// Leaves what `change` makes of those that are [known](LeftDialogs::known), and the others as they are. A file that is
    /// no list is written over, and one without any dialog is gone.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when it was not written, or may be lost with the power. What was there before stays, also when
    /// that cannot be read just now, but for an error at the very end: `change` is made then, and not sure to stay.
    pub fn change<T: Serialize + DeserializeOwned>(
        &self,
        session: &SessionId,
        change: impl FnOnce(Vec<T>) -> Vec<T>,
    ) -> Result<(), AgentFilesError> {
        let path = self.file(session)?;
        // Held until the new file is in place, with its sync: one that has its name before it is on disk could be empty
        // after a loss of power, and what it replaced would be gone.
        let lock = self.files.writing()?;
        let Entries { known, unreadable } = Entries::read(&path)?.unwrap_or(Entries {
            known: Vec::new(),
            unreadable: Vec::new(),
        });
        let not_written = |_| AgentFilesError::Disk {
            path: path.display().to_string(),
            reason: "the dialogs cannot be written as JSON".to_owned(),
        };
        let known = change(known).into_iter().map(serde_json::to_value);
        let known: Vec<Value> = known.collect::<Result<_, _>>().map_err(not_written)?;
        let after = [unreadable, known].concat();
        if after.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != ErrorKind::NotFound => Err(disk(&path, &error)),
                _ => Ok(()),
            };
        }
        let text = serde_json::to_string(&after).map_err(not_written)?;
        replace(&path, &text, Keeps::WithoutPower)?;
        // Whoever changes it next keeps this name too, or a later one.
        drop(lock);
        self.files.keep_names()
    }

    /// Every session of which dialogs are left, also one that ended.
    ///
    /// # Errors
    ///
    /// [`AgentFilesError`] when the directory cannot be read.
    pub fn sessions(&self) -> Result<Vec<SessionId>, AgentFilesError> {
        self.files.sessions_with("dialogs")
    }

    fn file(&self, session: &SessionId) -> Result<PathBuf, AgentFilesError> {
        self.files.file(session, "dialogs")
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    fn id() -> SessionId {
        SessionId::from("a1b2c3d4")
    }

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn dialogs_are_there_until_they_are_taken_out_and_only_i_can_read_them() {
        let dir = tempfile::tempdir().unwrap();
        let directory = dir.path().join("dialogs");
        let files = DialogFiles::new(&directory);
        let left = |session: &SessionId| files.read::<String>(session).unwrap().known;
        assert_eq!(left(&id()), Vec::<String>::new());
        for text in ["Which colour?", "Which size?"] {
            let change = |before: Vec<String>| before.into_iter().chain([text.into()]).collect();
            files.change(&id(), change).unwrap();
        }
        assert_eq!(left(&id()), ["Which colour?", "Which size?"]);
        assert_eq!(left(&SessionId::from("e5f6a7b8")), Vec::<String>::new());
        let path = directory.join("a1b2c3d4.dialogs");
        assert_eq!((mode(&directory), mode(&path)), (0o700, 0o600));
        assert_eq!(files.sessions().unwrap(), [id()]);

        files.change(&id(), |_: Vec<String>| Vec::new()).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_dialog_that_cannot_be_read_costs_no_other_and_stays_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let files = DialogFiles::new(dir.path());
        let path = dir.path().join("a1b2c3d4.dialogs");
        std::fs::write(&path, r#"["Which colour?",{"new":[1,2]}]"#).unwrap();
        let expected = LeftDialogs {
            known: vec!["Which colour?".to_owned()],
            unreadable: 1,
        };
        assert_eq!(files.read(&id()).unwrap(), expected);

        let answered = |_: Vec<String>| vec!["Red".to_owned()];
        files.change(&id(), answered).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, r#"[{"new":[1,2]},"Red"]"#);
        files.change(&id(), |_: Vec<String>| Vec::new()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, r#"[{"new":[1,2]}]"#);
    }

    #[test]
    fn a_file_that_is_no_list_is_not_taken_for_none_and_is_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let files = DialogFiles::new(dir.path());
        std::fs::write(dir.path().join("a1b2c3d4.dialogs"), "SECRET").unwrap();
        let error = files.read::<String>(&id()).unwrap_err();
        assert!(!format!("{error} {error:?}").contains("SECRET"));
        let one = |_: Vec<String>| vec!["Which colour?".to_owned()];
        files.change(&id(), one).unwrap();
        assert_eq!(files.read::<String>(&id()).unwrap().known, one(Vec::new()));

        // Something that cannot be read for another reason is not damaged.
        let other = SessionId::from("e5f6a7b8");
        std::fs::create_dir(dir.path().join("e5f6a7b8.dialogs")).unwrap();
        let read = files.read::<String>(&other).unwrap_err();
        assert_eq!(files.change(&other, one).unwrap_err(), read);
    }
}
