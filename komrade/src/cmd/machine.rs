//! `komrade machine`: the other machines this one trusts.
//!
//! Every command asks the local daemon, which is the one that is part of
//! the mesh, through the feature `fleet` of its control plane.

use std::path::PathBuf;

use clap::Args;
use komrade_control_client::SendError;
use komrade_fleet_client::{
    AddMachine, ListedMachine, MachineName, PairingTicket, Reach, RemoveMachine,
};
use komrade_machine::prelude::*;
use komrade_net::NetError;

use crate::cmd::CmdError;
use crate::cmd::local_daemon::ControlPlane;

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
pub(super) fn answer<T, E: std::error::Error>(
    daemon: &ControlPlane,
    answer: std::result::Result<std::result::Result<T, E>, SendError>,
) -> Result<T, CmdError> {
    match answer {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(refused)) => bail!(CmdError::failed(refused.to_string())),
        Err(unsent) => bail!(daemon.unsent(&unsent)),
    }
}

/// Have the daemon hand out a ticket, and print it.
pub async fn machine_pair(args: MachineArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.socket.into())?;
    let invitation = answer(&daemon, daemon.fleet().pair_machine().await)?;

    eprintln!(
        "On the machine that is to reach this one, within {} minutes, run:",
        invitation.expires_in_secs / 60
    );
    eprintln!();
    eprintln!("  komrade machine add <name> <ticket>");
    eprintln!();
    println!("{}", invitation.ticket.as_str());
    Ok(())
}

/// Pair with the machine that printed the ticket.
pub async fn machine_add(args: MachineAddArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.machine.socket.into())?;
    let add = AddMachine {
        name: MachineName::new(&args.name)
            .map_err(|_| CmdError::failed(NetError::InvalidName(args.name).to_string()))?,
        ticket: PairingTicket::new(args.ticket),
    };
    let machine = answer(&daemon, daemon.fleet().add_machine(add).await)?;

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
    let daemon = ControlPlane::at(args.socket.into())?;
    let machines = daemon
        .fleet()
        .list_machines()
        .await
        .map_err(|error| daemon.unread_answer(&error))?
        .map_err(|refused| CmdError::failed(refused.to_string()))?;

    if machines.is_empty() {
        println!(
            "No machines. Run `komrade machine pair` on the machine to reach, then `komrade machine add <name> <ticket>` here."
        );
    }
    for line in lines(&machines) {
        println!("{line}");
    }
    Ok(())
}

/// One line for each of `machines`: its name, how the two reach each other, and its key.
fn lines(machines: &[ListedMachine]) -> Vec<String> {
    let names = machines
        .iter()
        .map(|listed| listed.machine.name.as_str().len());
    let width = names.max().unwrap_or(0);
    machines
        .iter()
        .map(|ListedMachine { machine, reach }| {
            let status = match (reach, machine.inbound) {
                (Reach::Answers, true) => "reachable, may connect",
                (Reach::Answers, false) => "reachable",
                (Reach::Silent, true) => "unreachable, may connect",
                (Reach::Silent, false) => "unreachable",
                (Reach::NotAsked, _) => "may connect",
            };
            format!(
                "{:width$}  {:24}  {}",
                machine.name.as_str(),
                status,
                machine.id
            )
        })
        .collect()
}

/// Stop trusting a machine.
pub async fn machine_rm(args: MachineRmArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.machine.socket.into())?;
    // No machine has a name that is none.
    let name = MachineName::new(&args.name)
        .map_err(|_| CmdError::failed(NetError::UnknownMachine(args.name).to_string()))?;
    let remove = RemoveMachine { name };
    let removed = answer(&daemon, daemon.fleet().remove_machine(remove).await)?;

    println!(
        "Removed {}. It may not connect here any longer; if this machine added it, it lets this machine in until this machine is removed there too.",
        removed.name
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use komrade_control_api::RunId;
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration,
    };
    use komrade_fleet::{
        MemoryDaemonHealth, MemoryFleetStores, MemoryPairing, MemoryProjectDirs,
        MemoryProjectWorkspaces, MeshState, ProjectDir,
    };
    use komrade_fleet_client::PairedMachine;
    use komrade_fleet_server::{FleetContext, FleetServer};
    use tokio::net::UnixListener;

    use super::*;
    use crate::cmd::local_daemon::tests::{OlderDaemon, soon};

    /// A daemon in memory, with `pairing`.
    struct Daemon {
        stores: MemoryFleetStores,
        dirs: MemoryProjectDirs,
        pairing: MemoryPairing,
        health: MemoryDaemonHealth,
    }

    impl FleetContext for Daemon {
        type Stores = MemoryFleetStores;
        type Dirs = MemoryProjectDirs;
        type Pairing = MemoryPairing;
        type Health = MemoryDaemonHealth;

        fn stores(&self) -> &MemoryFleetStores {
            &self.stores
        }

        fn dirs(&self) -> &MemoryProjectDirs {
            &self.dirs
        }

        fn pairing(&self) -> &MemoryPairing {
            &self.pairing
        }

        fn health(&self) -> &MemoryDaemonHealth {
            &self.health
        }

        fn workspaces_root(&self) -> ProjectDir {
            ProjectDir::new("/srv/projects").unwrap()
        }

        fn this_machine(&self) -> MachineName {
            name("laptop")
        }

        fn me(&self) -> komrade_kernel::KomradeName {
            komrade_kernel::KomradeName::new("tom").unwrap()
        }
    }

    /// Listens on `socket` for as long as the server is held.
    fn listen(socket: &Path, pairing: MemoryPairing) -> ControlServer {
        let daemon = Daemon {
            stores: MemoryFleetStores::new(),
            dirs: MemoryProjectDirs::default(),
            pairing,
            health: MemoryDaemonHealth::default(),
        };
        let workspaces = MemoryProjectWorkspaces::default();
        let (fleet, _events) = FleetServer::start(daemon, workspaces, RunId::from_random_bits(1));
        let mut plane = Served::new(ControlServerConfiguration::default());
        plane.mount(fleet).unwrap();
        ControlServer::start(plane, UnixListener::bind(socket).unwrap())
    }

    fn name(text: &str) -> MachineName {
        MachineName::new(text).unwrap()
    }

    fn at(socket: &Path) -> MachineArgs {
        MachineArgs {
            socket: Some(socket.into()),
        }
    }

    fn add(socket: &Path, name: &str, ticket: &PairingTicket) -> MachineAddArgs {
        MachineAddArgs {
            name: name.to_owned(),
            ticket: ticket.as_str().to_owned(),
            machine: at(socket),
        }
    }

    fn rm(socket: &Path, name: &str) -> MachineRmArgs {
        MachineRmArgs {
            name: name.to_owned(),
            machine: at(socket),
        }
    }

    /// The ticket of the machine `9a`.
    fn ticket() -> PairingTicket {
        PairingTicket::new(MemoryPairing::ticket_of("9a").as_str())
    }

    #[tokio::test]
    async fn a_machine_is_added_and_removed_through_the_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _server = listen(
            &socket,
            MemoryPairing::with(MeshState::Joined {
                id: "3f".to_owned(),
                machines: vec![],
            }),
        );
        let machines = async || {
            let daemon = ControlPlane::at(at(&socket).socket.into()).unwrap();
            let listed = soon(daemon.fleet().list_machines()).await;
            lines(&listed.unwrap().unwrap())
        };

        soon(machine_pair(at(&socket))).await.unwrap();
        soon(machine_add(add(&socket, "devbox", &ticket())))
            .await
            .unwrap();
        soon(machine_list(at(&socket))).await.unwrap();
        let added = machines().await;
        soon(machine_rm(rm(&socket, "devbox"))).await.unwrap();

        assert_eq!(added, ["devbox  reachable                 9a"]);
        assert!(machines().await.is_empty());
    }

    #[tokio::test]
    async fn what_the_daemon_refuses_is_said_in_its_own_words() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let pairing = MemoryPairing::with(MeshState::Joined {
            id: "3f".to_owned(),
            machines: vec![],
        });
        let _server = listen(&socket, pairing.clone());
        let no_ticket = PairingTicket::new("9a");

        let unknown = soon(machine_rm(rm(&socket, "devbox"))).await;
        let never = soon(machine_rm(rm(&socket, "dev box"))).await;
        let misnamed = soon(machine_add(add(&socket, "dev box", &ticket()))).await;
        let without = soon(machine_add(add(&socket, "devbox", &no_ticket))).await;
        pairing.tell(MeshState::Off(komrade_fleet::OffMesh::Local));
        let local = soon(machine_list(at(&socket))).await;

        let said = |result: Result<(), CmdError>| result.unwrap_err().to_string();
        assert_eq!(said(unknown), "no machine named `devbox`");
        assert_eq!(said(never), "no machine named `dev box`");
        assert!(said(misnamed).starts_with("`dev box` cannot be a machine's name"));
        assert_eq!(said(without), "this is not a komrade pairing ticket");
        assert!(said(local).contains("relay_url"));
    }

    #[test]
    fn a_line_says_who_reaches_whom() {
        let listed = |name: &str, reach, inbound| ListedMachine {
            machine: PairedMachine {
                name: self::name(name),
                id: "9a".to_owned(),
                outbound: reach != Reach::NotAsked,
                inbound,
            },
            reach,
        };

        let lines = lines(&[
            listed("a", Reach::Answers, true),
            listed("b", Reach::Answers, false),
            listed("c", Reach::Silent, true),
            listed("d", Reach::Silent, false),
            listed("devbox", Reach::NotAsked, true),
        ]);

        assert_eq!(
            lines,
            [
                "a       reachable, may connect    9a",
                "b       reachable                 9a",
                "c       unreachable, may connect  9a",
                "d       unreachable               9a",
                "devbox  may connect               9a",
            ]
        );
    }

    #[tokio::test]
    async fn an_older_daemon_is_said_to_be_older() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _server = OlderDaemon::default().listen(&socket);

        let list = soon(machine_list(at(&socket))).await;

        let said = list.unwrap_err().to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");
    }

    #[tokio::test]
    async fn fails_clearly_when_no_daemon_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");

        let err = soon(machine_list(at(&socket))).await.unwrap_err();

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
