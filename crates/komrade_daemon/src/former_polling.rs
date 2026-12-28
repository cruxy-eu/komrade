//! What a daemon was last told to poll as a file, `polling.toml`, says it: where komrade v0.1.0 keeps it.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use komrade_fleet::PollingChoice;
use serde::Deserialize;

/// How long a daemon of before may take to write the file.
const READ_AGAIN_AFTER: Duration = Duration::from_millis(200);

#[derive(Deserialize)]
struct FormerPolling {
    #[serde(default)]
    stopped: bool,
    #[serde(default = "FormerPolling::default_github")]
    github: bool,
}

impl FormerPolling {
    fn default_github() -> bool {
        true
    }
}

/// The file is there, and what it says is not known.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{}`: {reason}", path.display())]
pub struct FormerPollingError {
    pub path: PathBuf,
    pub reason: String,
}

/// Reads the choice in `file`, for the archive to take over, or `None` where there is no such file. It writes nothing.
///
/// A file that is no choice is read once more after a moment, blocking, and is left out with a warning when it still is
/// none: the daemon that wrote it took it for no choice too.
///
/// # Errors
///
/// When the file cannot be read.
pub fn read_former_polling(file: &Path) -> Result<Option<PollingChoice>, FormerPollingError> {
    read_twice(file, || std::thread::sleep(READ_AGAIN_AFTER))
}

/// What a file holds.
enum Held {
    Nothing,
    Choice(PollingChoice),
    NoChoice { reason: String },
}

fn read_twice(
    file: &Path,
    wait: impl FnOnce(),
) -> Result<Option<PollingChoice>, FormerPollingError> {
    let mut held = read(file)?;
    if matches!(held, Held::NoChoice { .. }) {
        wait();
        held = read(file)?;
    }
    match held {
        Held::Nothing => Ok(None),
        Held::Choice(choice) => Ok(Some(choice)),
        Held::NoChoice { reason } => {
            tracing::warn!(
                file = %file.display(),
                reason = reason.trim(),
                "what the daemon was last told to poll is left out and never tried again: it polls everything"
            );
            Ok(None)
        }
    }
}

fn read(file: &Path) -> Result<Held, FormerPollingError> {
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound && is_nothing(file) => {
            return Ok(Held::Nothing);
        }
        Err(error) => {
            return Err(FormerPollingError {
                path: file.to_path_buf(),
                reason: error.to_string(),
            });
        }
    };
    let read = String::from_utf8(bytes)
        .map_err(|error| error.to_string())
        .and_then(|text| toml::from_str(&text).map_err(|error| error.to_string()));
    Ok(match read {
        Ok(FormerPolling { stopped, github }) => Held::Choice(PollingChoice { stopped, github }),
        Err(reason) => Held::NoChoice { reason },
    })
}

/// Whether there is nothing at `path`, not even a link that leads nowhere.
fn is_nothing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What v0.1.0 writes.
    const STOPPED: &str = "stopped = true\ngithub = false\n";
    const CHOICE: PollingChoice = PollingChoice {
        stopped: true,
        github: false,
    };

    fn left(text: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("polling.toml");
        fs::write(&file, text).unwrap();
        (dir, file)
    }

    #[test]
    fn the_file_of_v0_1_0_is_read_and_stays_as_it_is() {
        let (_dir, file) = left(STOPPED);

        assert_eq!(read_former_polling(&file), Ok(Some(CHOICE)));
        assert_eq!(fs::read_to_string(&file).unwrap(), STOPPED);
    }

    #[test]
    fn without_a_file_there_is_no_choice() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(
            read_former_polling(&dir.path().join("polling.toml")),
            Ok(None)
        );
    }

    #[test]
    fn a_file_that_is_being_written_is_read_once_more() {
        let (_dir, file) = left("stopped = ");

        let read = read_twice(&file, || fs::write(&file, STOPPED).unwrap());

        assert_eq!(read, Ok(Some(CHOICE)));
    }

    #[test]
    fn a_file_that_stays_no_choice_is_left_out_and_stays_as_it_is() {
        let (_dir, file) = left("stopped = ");

        assert_eq!(read_twice(&file, || {}), Ok(None));
        assert_eq!(fs::read_to_string(&file).unwrap(), "stopped = ");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_that_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let no_file = dir.path().join("directory");
        fs::create_dir(&no_file).unwrap();
        let leads_nowhere = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path().join("gone"), &leads_nowhere).unwrap();

        for file in [no_file, leads_nowhere] {
            let error = read_former_polling(&file).unwrap_err();
            assert!(error.to_string().contains(file.to_str().unwrap()));
        }
    }
}
