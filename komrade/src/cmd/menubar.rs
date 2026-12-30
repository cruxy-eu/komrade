use std::path::PathBuf;

use clap::Args;
use komrade_daemon::{Service, ServiceKind};
use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;

use crate::error::CmdError;
use crate::service::UserServices;

/// Arguments for installing the menu bar item.
#[derive(Args)]
pub struct MenubarArgs {
    /// Unix socket of the daemon to show [default: the daemon's default socket]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,
}

impl MenubarArgs {
    /// The binary showing the menu bar item, installed next to this one.
    const PROGRAM: &str = "komrade-menubar";

    fn to_args(&self) -> Vec<String> {
        match &self.socket {
            Some(socket) => vec![
                "--socket".to_string(),
                socket.to_string_lossy().into_owned(),
            ],
            None => Vec::new(),
        }
    }

    fn service(&self, dirs: &KomradeDirs) -> Result<Service, CmdError> {
        let komrade = std::env::current_exe()
            .or_raise(|| CmdError::failed("Failed to locate the komrade binary"))?;
        let program = komrade.with_file_name(Self::PROGRAM);
        if !program.is_file() {
            bail!(CmdError::failed(format!(
                "{} is not there: copy it from the archive of the release, or build it with `cargo install --path komrade_menubar`",
                program.display()
            )));
        }
        Ok(Service {
            kind: ServiceKind::MenuBar,
            program,
            args: self.to_args(),
            env: UserServices::env(),
            log: dirs.log("menubar"),
        })
    }
}

/// Install the menu bar item as a service that starts at login, and start it.
pub fn menubar_install(args: MenubarArgs) -> Result<(), CmdError> {
    if !cfg!(target_os = "macos") {
        bail!(CmdError::failed("The menu bar item needs macOS"));
    }
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let service = args.service(&dirs)?;
    let manager = UserServices::manager()?;
    // Installing waits for an earlier service to go away.
    let definition = tokio::task::block_in_place(|| manager.install(&service))
        .or_raise(|| CmdError::failed("Failed to install the menu bar item"))?;
    println!("Installed and started the komrade menu bar item.");
    println!("  definition: {}", definition.display());
    println!(
        "  runs:       {} {}",
        service.program.display(),
        service.args.join(" ")
    );
    println!("  log:        {}", service.log.display());
    Ok(())
}

/// Stop the menu bar item and remove its service.
pub fn menubar_uninstall() -> Result<(), CmdError> {
    let removed = UserServices::manager()?
        .uninstall(ServiceKind::MenuBar)
        .or_raise(|| CmdError::failed("Failed to uninstall the menu bar item"))?;
    match removed {
        Some(definition) => println!(
            "Stopped the komrade menu bar item and removed {}.",
            definition.display()
        ),
        None => println!("No komrade menu bar item is installed."),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_socket_is_carried_into_the_service() {
        let default = MenubarArgs { socket: None };
        let custom = MenubarArgs {
            socket: Some(PathBuf::from("/run/k.sock")),
        };

        assert!(default.to_args().is_empty());
        assert_eq!(custom.to_args(), vec!["--socket", "/run/k.sock"]);
    }
}
