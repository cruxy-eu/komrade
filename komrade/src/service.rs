//! What installing one of komrade's processes as a service needs from this
//! machine and from the shell that installs it.

use std::path::PathBuf;
use std::process::Command;

use komrade_daemon::ServiceManager;
use komrade_machine::prelude::*;

use crate::error::CmdError;
use crate::runtime::WHERE_TERMINALS_ARE;

/// The services of the current user.
pub struct UserServices;

impl UserServices {
    /// The variables a service takes over from the shell that installs it.
    /// A service does not inherit the shell's environment, so without `PATH`
    /// the daemon would not find `tmux` and `git`, and without the directories
    /// it would read others than the CLI and the hooks write.
    const ENV: [&str; 5] = [
        "PATH",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_RUNTIME_DIR",
    ];

    /// The environment a service installed from this shell runs in.
    pub fn env() -> Vec<(String, String)> {
        Self::ENV
            .iter()
            .chain(&WHERE_TERMINALS_ARE)
            .filter_map(|name| Some((name.to_string(), std::env::var(name).ok()?)))
            .collect()
    }

    /// The service manager of this machine, for the current user.
    pub fn manager() -> Result<ServiceManager, CmdError> {
        let home = std::env::home_dir().ok_or_raise(|| CmdError::failed("No home directory"))?;
        if cfg!(target_os = "macos") {
            let output = Command::new("id")
                .arg("-u")
                .output()
                .or_raise(|| CmdError::failed("Failed to read the user id"))?;
            Ok(ServiceManager::Launchd {
                agents_dir: home.join("Library/LaunchAgents"),
                uid: String::from_utf8_lossy(&output.stdout).trim().to_string(),
            })
        } else if cfg!(target_os = "linux") {
            let config = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".config"));
            Ok(ServiceManager::Systemd {
                units_dir: config.join("systemd/user"),
            })
        } else {
            bail!(CmdError::failed(
                "Installing a service needs launchd or systemd"
            ))
        }
    }
}
