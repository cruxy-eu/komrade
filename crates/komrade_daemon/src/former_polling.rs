//! What a daemon was last told to poll as a file, `polling.toml`, says it: where komrade v0.1.0 keeps it.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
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

/// Reads the choice in `file`, for the archive to take over, or `None` where there is no such file. It writes nothing.
///
/// A file that cannot be read, or that holds no choice, is read once more after a moment, blocking. When that is no
/// better it is left out with a warning: the choice is made again in one click, and no reason for a daemon not to start.
pub fn read_former_polling(file: &Path) -> Option<PollingChoice> {
    read_twice(file, || std::thread::sleep(READ_AGAIN_AFTER))
}

fn read_twice(file: &Path, wait: impl FnOnce()) -> Option<PollingChoice> {
    let read = read(file).or_else(|_| {
        wait();
        read(file)
    });
    read.unwrap_or_else(|reason| {
        tracing::warn!(
            file = %file.display(),
            reason = reason.trim(),
            "what the daemon was last told to poll is not known, and the file is never read again: GitHub is polled \
             until it is switched off again"
        );
        None
    })
}

/// The choice in `file`, or none where there is no such file. Fails with why what is there is not known.
fn read(file: &Path) -> Result<Option<PollingChoice>, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound && is_nothing(file) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let FormerPolling { stopped, github } =
        toml::from_str(&text).map_err(|error| error.to_string())?;
    Ok(Some(PollingChoice { stopped, github }))
}

/// Whether there is nothing at `path`, not even a link that leads nowhere.
fn is_nothing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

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

        assert_eq!(read_former_polling(&file), Some(CHOICE));
        assert_eq!(fs::read_to_string(&file).unwrap(), STOPPED);
    }

    #[test]
    fn without_a_file_there_is_no_choice() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(read_former_polling(&dir.path().join("polling.toml")), None);
    }

    #[test]
    fn a_file_that_is_being_written_is_read_once_more() {
        let (_dir, file) = left("stopped = ");

        let read = read_twice(&file, || fs::write(&file, STOPPED).unwrap());

        assert_eq!(read, Some(CHOICE));
    }

    #[test]
    fn a_file_that_stays_no_choice_is_left_out_and_stays_as_it_is() {
        let (_dir, file) = left("stopped = ");

        assert_eq!(read_twice(&file, || {}), None);
        assert_eq!(fs::read_to_string(&file).unwrap(), "stopped = ");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let no_file = dir.path().join("directory");
        fs::create_dir(&no_file).unwrap();
        let leads_nowhere = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path().join("gone"), &leads_nowhere).unwrap();

        for file in [no_file, leads_nowhere] {
            assert!(read(&file).is_err());
            assert_eq!(read_twice(&file, || {}), None);
        }
    }
}
