//! `komrade machine`: the other machines this one trusts.
//!
//! Every command asks the local daemon, which is the one that is part of
//! the mesh.

use std::path::PathBuf;

use clap::Args;
use komrade_api_client::{AddMachineRequest, ApiClient, MachinesError, RequestError};
use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;

use crate::cmd::CmdError;

/// Arguments every `komrade machine` command takes.
#[derive(Args)]
pub struct MachineArgs {
    /// The daemon's Unix socket [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,
}

/// Arguments for `komrade machine add`.
#[derive(Args)]
pub struct MachineAddArgs {
    /// What to call the machine
    pub name: String,

    /// The ticket `komrade machine pair` printed on it
    pub ticket: String,

    #[command(flatten)]
    pub machine: MachineArgs,
}

/// Arguments for `komrade machine rm`.
#[derive(Args)]
pub struct MachineRmArgs {
    /// The machine's name
    pub name: String,

    #[command(flatten)]
    pub machine: MachineArgs,
}

/// The local daemon, as the machine commands reach it.
struct LocalDaemon {
    client: ApiClient,
    socket: PathBuf,
}

impl LocalDaemon {
    fn at(args: MachineArgs) -> Result<Self, CmdError> {
        let socket = args
            .socket
            .or_else(|| {
                KomradeDirs::from_env()
                    .ok()
                    .map(|dirs| dirs.socket("daemon"))
            })
            .ok_or_raise(|| CmdError::failed("No location for the daemon socket; pass --socket"))?;
        let client = ApiClient::unix(&socket)
            .or_raise(|| CmdError::failed("Failed to create API client"))?;
        Ok(Self { client, socket })
    }

    /// What the daemon answered, or why the command failed, in the
    /// daemon's own words when it gave any.
    fn answer<T>(
        &self,
        answer: std::result::Result<T, RequestError<MachinesError>>,
    ) -> Result<T, CmdError> {
        match answer {
            Ok(answer) => Ok(answer),
            Err(RequestError::Transport(e)) if e.is_connect() => {
                bail!(CmdError::failed(format!(
                    "No komrade daemon running (nothing listening on {}). Start one with `komrade daemon`.",
                    self.socket.display()
                )))
            }
            Err(RequestError::Http { message, .. }) => bail!(CmdError::failed(message)),
            Err(e) => Err(e).or_raise(|| CmdError::failed("The daemon did not answer")),
        }
    }
}

/// Have the daemon hand out a ticket, and print it.
pub async fn machine_pair(args: MachineArgs) -> Result<(), CmdError> {
    let daemon = LocalDaemon::at(args)?;
    let pair = daemon.answer(daemon.client.machines().pair().await)?;

    eprintln!(
        "On the other machine, within {} minutes, run:",
        pair.expires_in_secs / 60
    );
    eprintln!();
    eprintln!("  komrade machine add <name> <ticket>");
    eprintln!();
    println!("{}", pair.ticket);
    Ok(())
}

/// Pair with the machine that printed the ticket.
pub async fn machine_add(args: MachineAddArgs) -> Result<(), CmdError> {
    let daemon = LocalDaemon::at(args.machine)?;
    let request = AddMachineRequest {
        name: args.name,
        ticket: args.ticket,
    };
    let machine = daemon.answer(daemon.client.machines().add(&request).await)?;

    println!("Added {} ({})", machine.name, machine.id);
    Ok(())
}

/// Print the machines the daemon trusts and whether each answers.
pub async fn machine_list(args: MachineArgs) -> Result<(), CmdError> {
    let daemon = LocalDaemon::at(args)?;
    let machines = daemon.answer(daemon.client.machines().list().await)?;

    if machines.is_empty() {
        println!(
            "No machines. Run `komrade machine pair` on another machine, then `komrade machine add <name> <ticket>` here."
        );
        return Ok(());
    }
    let width = machines.iter().map(|m| m.name.len()).max().unwrap_or(0);
    for machine in machines {
        let status = if machine.reachable {
            "reachable"
        } else {
            "unreachable"
        };
        println!("{:width$}  {:11}  {}", machine.name, status, machine.id);
    }
    Ok(())
}

/// Stop trusting a machine.
pub async fn machine_rm(args: MachineRmArgs) -> Result<(), CmdError> {
    let daemon = LocalDaemon::at(args.machine)?;
    daemon.answer(daemon.client.machines().remove(&args.name).await)?;

    println!(
        "Removed {}. It still trusts this machine until it is removed there too.",
        args.name
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fails_clearly_when_no_daemon_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");

        let err = machine_list(MachineArgs {
            socket: Some(socket.clone()),
        })
        .await
        .unwrap_err();

        let CmdError::Failed(message) = &*err;
        assert!(
            message.starts_with(&format!(
                "No komrade daemon running (nothing listening on {})",
                socket.display()
            )),
            "{message}"
        );
    }
}
