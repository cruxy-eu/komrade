//! `komrade-menubar`: an item in the macOS menu bar showing whether the
//! komrade daemon is active, idle or not running and how much agents ask me,
//! with a menu to start and stop the daemon's polling.

// Only the AppKit part uses all of it, and the rest is tested on every platform.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod daemon;
#[cfg(target_os = "macos")]
mod status_item;
mod waiting;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use komrade_dirs::KomradeDirs;

use daemon::DaemonProbe;

#[derive(Parser)]
#[command(name = "komrade-menubar")]
#[command(about = "A macOS menu bar item showing whether the komrade daemon is active")]
#[command(version)]
struct Args {
    /// Unix socket of the daemon to show [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    socket: Option<PathBuf>,
}

impl Args {
    fn probe(self) -> Result<DaemonProbe, Box<dyn std::error::Error>> {
        let socket = match self.socket {
            Some(socket) => socket,
            None => KomradeDirs::from_env()?.socket("daemon"),
        };
        Ok(DaemonProbe::new(socket)?)
    }

    #[cfg(target_os = "macos")]
    fn run(self) -> Result<(), Box<dyn std::error::Error>> {
        let probe = self.probe()?;
        let mtm = objc2::MainThreadMarker::new().ok_or("not on the main thread")?;
        status_item::StatusItem::new(mtm).run(probe)
    }

    #[cfg(not(target_os = "macos"))]
    fn run(self) -> Result<(), Box<dyn std::error::Error>> {
        // Still asked once, so the daemon side is exercised on every platform.
        let status = self.probe()?.status();
        Err(format!("the menu bar item needs macOS ({})", status.description()).into())
    }
}

fn main() -> ExitCode {
    match Args::parse().run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
