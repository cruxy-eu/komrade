//! `komrade machine`: the other machines this one trusts.
//!
//! Every command asks the local daemon, which is the one that is part of
//! the mesh.

use std::path::PathBuf;

use clap::Args;
use komrade_api_client::{AddMachineRequest, MachinesError, RequestError};
use komrade_machine::prelude::*;

use crate::cmd::CmdError;
use crate::cmd::local_daemon::LocalDaemon;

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

/// What the daemon answered, or why the command failed, in the daemon's
/// own words when it gave any.
fn answer<T>(
    daemon: &LocalDaemon,
    answer: std::result::Result<T, RequestError<MachinesError>>,
) -> Result<T, CmdError> {
    match answer {
        Err(RequestError::Http { message, .. }) => bail!(CmdError::failed(message)),
        answer => daemon.answer(answer, "The daemon did not answer"),
    }
}

/// Have the daemon hand out a ticket, and print it.
pub async fn machine_pair(args: MachineArgs) -> Result<(), CmdError> {
    let daemon = LocalDaemon::at(args.socket)?;
    let pair = answer(&daemon, daemon.client.machines().pair().await)?;

    eprintln!(
        "On the machine that is to reach this one, within {} minutes, run:",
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
    let daemon = LocalDaemon::at(args.machine.socket)?;
    let request = AddMachineRequest {
        name: args.name,
        ticket: args.ticket,
    };
    let machine = answer(&daemon, daemon.client.machines().add(&request).await)?;

    println!("Added {} ({})", machine.name, machine.id);
    if !machine.inbound {
        println!(
            "This machine reaches it. It does not reach this machine, unless it adds this machine too."
        );
    }
    Ok(())
}

/// Print the machines the daemon trusts and whether each answers.
pub async fn machine_list(args: MachineArgs) -> Result<(), CmdError> {
    let daemon = LocalDaemon::at(args.socket)?;
    let machines = answer(&daemon, daemon.client.machines().list().await)?;

    if machines.is_empty() {
        println!(
            "No machines. Run `komrade machine pair` on the machine to reach, then `komrade machine add <name> <ticket>` here."
        );
        return Ok(());
    }
    let width = machines.iter().map(|m| m.name.len()).max().unwrap_or(0);
    for machine in machines {
        let status = match (machine.outbound, machine.reachable, machine.inbound) {
            (true, true, true) => "reachable, may connect",
            (true, true, false) => "reachable",
            (true, false, true) => "unreachable, may connect",
            (true, false, false) => "unreachable",
            (false, _, _) => "may connect",
        };
        println!("{:width$}  {:24}  {}", machine.name, status, machine.id);
    }
    Ok(())
}

/// Stop trusting a machine.
pub async fn machine_rm(args: MachineRmArgs) -> Result<(), CmdError> {
    let daemon = LocalDaemon::at(args.machine.socket)?;
    answer(&daemon, daemon.client.machines().remove(&args.name).await)?;

    println!(
        "Removed {}. It may not connect here any longer; if this machine added it, it lets this machine in until this machine is removed there too.",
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
