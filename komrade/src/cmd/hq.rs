//! `komrade hq`: opens komrade HQ, the desktop app, which is a binary of its own next to this one.

use std::fs::{self, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;

use crate::error::CmdError;
use crate::local_daemon::SocketArgs;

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
    /// How many bytes the log may have when the app starts. A longer one becomes the old log, in place of the one before.
    const LONGEST_LOG: u64 = 5 * 1024 * 1024;

    /// The app next to `komrade`, or next to the file that `komrade` is a symlink to.
    fn next_to(komrade: &Path, socket: Option<PathBuf>, log: PathBuf) -> Result<Self, CmdError> {
        let next_to = |komrade: &Path| komrade.with_file_name(Self::PROGRAM);
        let expected = next_to(komrade);
        let beyond_links = komrade.canonicalize().ok().map(|komrade| next_to(&komrade));
        let program = [Some(expected.clone()), beyond_links]
            .into_iter()
            .flatten()
            .find(|program| program.is_file())
            .ok_or_raise(|| {
                CmdError::failed(format!(
                    "komrade HQ is not installed: there is no {}. Install it with `cargo install --path komrade_hq`, \
                     or put the `komrade_hq` of the release archive for macOS there.",
                    expected.display()
                ))
            })?;
        Ok(Self {
            program,
            socket,
            log,
        })
    }

    /// Where the log is that became too long.
    fn old_log(&self) -> PathBuf {
        self.log.with_extension("log.old")
    }

    /// What starts the app, which goes on when this command ends and when its terminal closes.
    fn command(&self) -> Result<Command, CmdError> {
        let no_log = || CmdError::failed(format!("Failed to write the log {}", self.log.display()));
        if let Some(directory) = self.log.parent() {
            fs::create_dir_all(directory).or_raise(no_log)?;
        }
        if fs::metadata(&self.log).is_ok_and(|log| log.len() > Self::LONGEST_LOG) {
            fs::rename(&self.log, self.old_log()).or_raise(no_log)?;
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
            .stderr(log);
        in_a_session_of_its_own(&mut command);
        Ok(command)
    }
}

/// Has `command` run in a session of its own, which has no terminal: closing a terminal ends what is in its session.
fn in_a_session_of_its_own(command: &mut Command) {
    let leave = || rustix::process::setsid().map(|_| ()).map_err(Into::into);
    // SAFETY: between the fork and the exec only what is safe in a signal handler may run, and this is one system
    // call, which allocates nothing and takes no lock.
    unsafe {
        command.pre_exec(leave);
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
    use rustix::process::{Pid, getsid};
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
    #[test]
    fn the_app_is_found_next_to_the_file_that_komrade_is_a_symlink_to() {
        let directory = TempDir::new().unwrap();
        let (bin, opt) = (directory.path().join("bin"), directory.path().join("opt"));
        for directory in [&bin, &opt] {
            fs::create_dir(directory).unwrap();
        }
        for program in ["komrade", "komrade_hq"] {
            fs::write(opt.join(program), "").unwrap();
        }
        let link = bin.join("komrade");
        std::os::unix::fs::symlink(opt.join("komrade"), &link).unwrap();
        let program = || {
            App::next_to(&link, None, bin.join("hq.log"))
                .unwrap()
                .program
        };

        let beyond = program();
        fs::write(bin.join("komrade_hq"), "").unwrap();
        let next_to_the_link = program();

        assert_eq!(beyond, opt.canonicalize().unwrap().join("komrade_hq"));
        assert_eq!(next_to_the_link, bin.join("komrade_hq"));
    }

    #[test]
    fn a_log_that_is_too_long_becomes_the_old_one_and_a_new_one_starts() {
        let directory = TempDir::new().unwrap();
        let data = directory.path().join("data");
        fs::create_dir(&data).unwrap();
        fs::write(data.join("hq.log.old"), "older").unwrap();
        let length = |name: &str| fs::metadata(data.join(name)).unwrap().len();

        let log = fs::File::create(data.join("hq.log")).unwrap();
        log.set_len(App::LONGEST_LOG).unwrap();
        command(&directory, None);
        let kept = (length("hq.log"), length("hq.log.old"));
        log.set_len(App::LONGEST_LOG + 1).unwrap();
        command(&directory, None);

        assert_eq!(kept, (App::LONGEST_LOG, 5));
        assert_eq!(length("hq.log"), 0);
        assert_eq!(length("hq.log.old"), App::LONGEST_LOG + 1);
    }

    /// It ends once the file `seen` is next to it, or after ten seconds.
    const SCRIPT: &str = r#"#!/bin/sh
echo "says $*"
echo "complains" >&2
cat
tries=0
while [ ! -e "$(dirname "$0")/seen" ] && [ $tries -lt 100 ]; do
    sleep 0.1
    tries=$((tries + 1))
done
"#;

    #[test]
    fn the_app_runs_in_a_session_of_its_own_and_says_everything_in_its_log() {
        let directory = TempDir::new().unwrap();
        let mut command = command(&directory, Some("/run/k.sock"));
        // Another process writes it: a file that a process has open for writing does not run, and a test that starts
        // something meanwhile would hold it open.
        let written = Command::new("/bin/sh")
            .args(["-c", r#"printf '%s' "$1" > "$2" && chmod +x "$2""#, "sh"])
            .arg(SCRIPT)
            .arg(command.get_program())
            .status()
            .unwrap();
        assert!(written.success());

        let mut app = command.spawn().unwrap();
        let pid = Pid::from_child(&app);
        let session = getsid(Some(pid));
        fs::write(directory.path().join("seen"), "").unwrap();
        app.wait().unwrap();

        assert_eq!(session, Ok(pid));
        assert_eq!(
            fs::read_to_string(directory.path().join("data/hq.log")).unwrap(),
            "says --socket /run/k.sock\ncomplains\n"
        );
    }
}
