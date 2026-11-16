use crate::{MachineId, NetError};
use exn::{Result, ResultExt};
use iroh::SecretKey;
use std::io::ErrorKind;
use std::path::Path;

/// The secret key of a daemon. Whoever holds it is that machine.
#[derive(Debug, Clone)]
pub struct Identity(pub(crate) SecretKey);

impl Identity {
    pub fn generate() -> Self {
        Self(SecretKey::generate())
    }

    /// The identity kept in `file`; a new one is made and kept there, readable
    /// by its owner only, when there is none yet.
    pub fn load_or_create(file: &Path) -> Result<Self, NetError> {
        let failed = || NetError::Key(file.to_path_buf());
        if !file.exists() {
            Self::generate().keep(file).or_raise(failed)?;
        }
        std::fs::read_to_string(file)
            .or_raise(failed)?
            .trim()
            .parse()
            .map(Self)
            .or_raise(failed)
    }

    pub fn id(&self) -> MachineId {
        MachineId(self.0.public())
    }

    /// Keep this identity in `file`, unless one is kept there already.
    ///
    /// The key is written beside `file` and linked into place, so `file`
    /// is never there without a whole key in it, and of two daemons that
    /// start at once one keeps its key and the other finds it.
    fn keep(&self, file: &Path) -> std::io::Result<()> {
        use std::io::Write;

        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let unfinished = file.with_extension(format!("key.{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&unfinished);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let hex: String = self
            .0
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let kept = (|| {
            let mut key = options.open(&unfinished)?;
            writeln!(key, "{hex}")?;
            key.sync_all()?;
            match std::fs::hard_link(&unfinished, file) {
                Err(e) if e.kind() != ErrorKind::AlreadyExists => Err(e),
                _ => Ok(()),
            }
        })();
        let _ = std::fs::remove_file(&unfinished);
        kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_identity_is_kept_and_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data/secret.key");

        let made = Identity::load_or_create(&file).unwrap();
        let read = Identity::load_or_create(&file).unwrap();

        assert_eq!(made.id(), read.id());
    }

    #[cfg(unix)]
    #[test]
    fn only_its_owner_can_read_the_key() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("secret.key");

        Identity::load_or_create(&file).unwrap();

        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn an_empty_key_file_is_an_error_not_a_new_identity() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("secret.key");
        std::fs::write(&file, "").unwrap();

        assert!(Identity::load_or_create(&file).is_err());
    }

    #[test]
    fn a_key_that_is_kept_already_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("secret.key");
        let first = Identity::load_or_create(&file).unwrap();

        Identity::generate().keep(&file).unwrap();

        assert_eq!(Identity::load_or_create(&file).unwrap().id(), first.id());
    }

    #[test]
    fn nothing_is_left_beside_the_key_after_keeping_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("secret.key");

        Identity::load_or_create(&file).unwrap();

        let files: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|file| file.unwrap().file_name())
            .collect();
        assert_eq!(files, ["secret.key"]);
    }

    #[test]
    fn a_damaged_key_is_an_error_not_a_new_identity() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("secret.key");
        std::fs::write(&file, "not a key").unwrap();

        assert!(Identity::load_or_create(&file).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "not a key");
    }
}
