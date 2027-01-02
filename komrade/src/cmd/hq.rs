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

/// What the app says of a window that is open for the same daemon.
#[derive(Debug, PartialEq, Eq)]
enum OpenWindow {
    None,
    /// It is in front now, in words.
    InFront(String),
    /// It did not come to the front, and why, in words.
    StaysWhereItIs(String),
}

impl App {
    /// How the app ends when it is only asked for an open window: none is there, or it stays where it is. The `ExitCode` of its
    /// module `second_start` has the same numbers.
    const NONE_IS_OPEN: i32 = 3;
    const STAYS_WHERE_IT_IS: i32 = 4;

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

    /// What runs the app for its daemon.
    fn program(&self) -> Command {
        let mut command = Command::new(&self.program);
        if let Some(socket) = &self.socket {
            command.arg("--socket").arg(socket);
        }
        command
    }

    /// Has the window that is open come to the front. An app that cannot be asked, such as an older one, has none: it is
    /// started, and looks for itself.
    fn bring_to_front(&self) -> OpenWindow {
        let mut asks = self.program();
        let Ok(said) = asks.arg("--bring-to-front").stdin(Stdio::null()).output() else {
            return OpenWindow::None;
        };
        let words = |said: &[u8]| String::from_utf8_lossy(said).trim().to_owned();
        match said.status.code() {
            Some(0) => OpenWindow::InFront(words(&said.stdout)),
            Some(Self::STAYS_WHERE_IT_IS) => OpenWindow::StaysWhereItIs(words(&said.stderr)),
            Some(Self::NONE_IS_OPEN) | Some(_) | None => OpenWindow::None,
        }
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
        let mut command = self.program();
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

/// Open komrade HQ, and leave it running, or bring the window to the front that is open already.
pub fn hq(args: SocketArgs) -> Result<(), CmdError> {
    if !cfg!(target_os = "macos") {
        bail!(CmdError::failed("komrade HQ needs macOS"));
    }
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let komrade = std::env::current_exe()
        .or_raise(|| CmdError::failed("Failed to locate the komrade binary"))?;
    let app = App::next_to(&komrade, args.socket, dirs.log("hq"))?;
    match app.bring_to_front() {
        OpenWindow::InFront(says) => {
            println!("{says}");
            return Ok(());
        }
        OpenWindow::StaysWhereItIs(says) => bail!(CmdError::failed(says)),
        OpenWindow::None => {}
    }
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
    use komrade_git::write_program;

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

    #[test]
    fn an_open_window_comes_to_the_front_and_every_other_end_starts_the_app() {
        let directory = TempDir::new().unwrap();
        let program = directory.path().join("komrade_hq");
        fs::write(&program, "").unwrap();
        let socket = Some(PathBuf::from("/run/k.sock"));
        let komrade = directory.path().join("komrade");
        let app = App::next_to(&komrade, socket, directory.path().join("hq.log")).unwrap();
        let ends_with = |code: &str| {
            let script = format!("#!/bin/sh\necho \"out $*\"\necho err >&2\nexit {code}\n");
            write_program(&program, &script);
            app.bring_to_front()
        };

        let in_front = "out --socket /run/k.sock --bring-to-front".to_owned();
        assert_eq!(ends_with("0"), OpenWindow::InFront(in_front));
        assert_eq!(ends_with("4"), OpenWindow::StaysWhereItIs("err".to_owned()));
        // None is open, something failed, and an older app that does not know the question.
        for code in ["3", "1", "2"] {
            assert_eq!(ends_with(code), OpenWindow::None, "{code}");
        }
        assert!(!directory.path().join("hq.log").exists(), "nothing started");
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
        write_program(Path::new(command.get_program()), SCRIPT);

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
