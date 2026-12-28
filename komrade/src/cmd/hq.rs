//! `komrade hq`: opens komrade HQ, the desktop app, which is a binary of its own next to this one.

use std::fs::{self, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;

use crate::cmd::{CmdError, SocketArgs};

/// The app that this command opens.
struct App {
    program: PathBuf,
    /// The daemon that it follows, or none for the default one.
    socket: Option<PathBuf>,
    /// Where what it says goes: it outlives the terminal that opened it.
    log: PathBuf,
}

impl App {
    /// The binary of the app, installed next to `komrade`.
    const PROGRAM: &str = "komrade_hq";

    fn next_to(komrade: &Path, socket: Option<PathBuf>, log: PathBuf) -> Result<Self, CmdError> {
        let program = komrade.with_file_name(Self::PROGRAM);
        if !program.is_file() {
            bail!(CmdError::failed(format!(
                "komrade HQ is not installed: there is no {}. Install it with `cargo install --path komrade_hq`, or \
                 put the `komrade_hq` of the release archive for macOS there.",
                program.display()
            )));
        }
        Ok(Self {
            program,
            socket,
            log,
        })
    }

    /// What starts the app, which goes on when this command ends and when its terminal closes.
    fn command(&self) -> Result<Command, CmdError> {
        let no_log = || CmdError::failed(format!("Failed to write the log {}", self.log.display()));
        if let Some(directory) = self.log.parent() {
            fs::create_dir_all(directory).or_raise(no_log)?;
        }
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .or_raise(no_log)?;
        let mut command = Command::new(&self.program);
        if let Some(socket) = &self.socket {
            command.arg("--socket").arg(socket);
        }
        command
            .stdin(Stdio::null())
            .stdout(log.try_clone().or_raise(no_log)?)
            .stderr(log)
            // Closing a terminal ends the processes of its group.
            .process_group(0);
        Ok(command)
    }
}

/// Open komrade HQ, and leave it running.
pub fn hq(args: SocketArgs) -> Result<(), CmdError> {
    if !cfg!(target_os = "macos") {
        bail!(CmdError::failed("komrade HQ needs macOS"));
    }
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let komrade = std::env::current_exe()
        .or_raise(|| CmdError::failed("Failed to locate the komrade binary"))?;
    let app = App::next_to(&komrade, args.socket, dirs.log("hq"))?;
    app.command()?
        .spawn()
        .or_raise(|| CmdError::failed(format!("Failed to start {}", app.program.display())))?;
    println!("Opening komrade HQ.");
    println!("  log: {}", app.log.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// What starts the app that is installed next to `komrade` in `directory`.
    fn command(directory: &TempDir, socket: Option<&str>) -> Command {
        fs::write(directory.path().join("komrade_hq"), "").unwrap();
        App::next_to(
            &directory.path().join("komrade"),
            socket.map(PathBuf::from),
            directory.path().join("data/hq.log"),
        )
        .unwrap()
        .command()
        .unwrap()
    }

    #[test]
    fn the_app_next_to_komrade_starts_with_a_log() {
        let directory = TempDir::new().unwrap();

        let command = command(&directory, None);

        assert_eq!(command.get_program(), directory.path().join("komrade_hq"));
        assert_eq!(command.get_args().count(), 0);
        assert!(directory.path().join("data/hq.log").is_file());
    }

    #[test]
    fn the_app_follows_the_daemon_that_the_command_names() {
        let directory = TempDir::new().unwrap();

        let command = command(&directory, Some("/run/k.sock"));

        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["--socket", "/run/k.sock"]
        );
    }

    #[test]
    fn an_app_that_is_not_installed_says_how_to_get_it() {
        let directory = TempDir::new().unwrap();
        let komrade = directory.path().join("komrade");

        let refused = App::next_to(&komrade, None, directory.path().join("hq.log"))
            .err()
            .expect("there is no app")
            .to_string();

        assert!(refused.contains("not installed"), "{refused}");
        assert!(
            refused.contains("cargo install --path komrade_hq"),
            "{refused}"
        );
        assert!(refused.contains("release archive"), "{refused}");
    }
}
