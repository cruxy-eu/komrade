//! How whatever runs in a pane reads the terminal of it.

use std::path::Path;

use rustix::fs::{Mode, OFlags, open};
use rustix::termios::{LocalModes, tcgetattr};

/// What a program gets of what is typed in its terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reads {
    /// Each key as it comes, as a shell does while it waits for a command in its line editor, and as a program does that
    /// asks a question.
    EachKey,
    /// A line once it is ended. The terminal itself shows what is typed until then, as it does while a shell starts,
    /// which then shows it a second time.
    WholeLines,
}

/// Why it is not known how a terminal is read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the terminal `{tty}` cannot be looked at: {reason}")]
pub(super) struct TtyError {
    tty: String,
    reason: String,
}

/// How the terminal `tty` is read now. Looking changes nothing of it.
pub(super) fn reads(tty: &Path) -> Result<Reads, TtyError> {
    let failed = |error: rustix::io::Errno| TtyError {
        tty: tty.display().to_string(),
        reason: error.to_string(),
    };
    // Without `NOCTTY` it could become the terminal of the daemon.
    let flags = OFlags::RDONLY | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let terminal = open(tty, flags, Mode::empty()).map_err(failed)?;
    let modes = tcgetattr(&terminal).map_err(failed)?.local_modes;
    Ok(match modes.contains(LocalModes::ICANON) {
        true => Reads::WholeLines,
        false => Reads::EachKey,
    })
}

#[cfg(test)]
pub(super) mod test_helpers {
    use std::ffi::OsString;
    use std::os::fd::OwnedFd;
    use std::os::unix::ffi::OsStringExt;
    use std::path::PathBuf;

    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    use rustix::termios::{OptionalActions, tcsetattr};

    use super::*;

    /// A terminal of the system with no program in it, open for as long as this is there.
    pub(in crate::pty) struct TestTty {
        path: PathBuf,
        terminal: OwnedFd,
        _keyboard: OwnedFd,
    }

    impl TestTty {
        pub(in crate::pty) fn new() -> Self {
            let keyboard = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
            grantpt(&keyboard).unwrap();
            unlockpt(&keyboard).unwrap();
            let name = ptsname(&keyboard, Vec::new()).unwrap();
            let path = PathBuf::from(OsString::from_vec(name.into_bytes()));
            let terminal = open(&path, OFlags::RDWR | OFlags::NOCTTY, Mode::empty()).unwrap();
            Self {
                path,
                terminal,
                _keyboard: keyboard,
            }
        }

        pub(in crate::pty) fn path(&self) -> &Path {
            &self.path
        }

        /// Has it read as a shell reads that shows its prompt.
        pub(in crate::pty) fn reads_each_key(&self) {
            let mut modes = tcgetattr(&self.terminal).unwrap();
            modes.local_modes -= LocalModes::ICANON | LocalModes::ECHO;
            tcsetattr(&self.terminal, OptionalActions::Now, &modes).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::TestTty;
    use super::*;

    #[test]
    fn a_terminal_reads_whole_lines_until_a_line_editor_reads_each_key() {
        let shell = TestTty::new();
        assert_eq!(reads(shell.path()), Ok(Reads::WholeLines));
        shell.reads_each_key();
        assert_eq!(reads(shell.path()), Ok(Reads::EachKey));
    }

    #[test]
    fn what_is_no_terminal_is_not_read() {
        assert!(reads(Path::new("/dev/null")).is_err());
        assert!(reads(Path::new("/dev/no-such-tty")).is_err());
    }
}
