//! The pairing of this machine with others, as the fleet serves it on the control plane, over the daemon's place on
//! the mesh.

use komrade_fleet::{
    AddMachineError, Invitation, ListMachinesError, MeshState, OffMesh, PairMachineError,
    PairedMachine, Pairing, PairingTicket, Reach, RemoveMachineError,
};
use komrade_kernel::MachineName;
use komrade_net::{MachineEntry, Mesh, NetError, PairTicket};

use crate::mesh::MeshPlace;

/// Pairs this machine with others over the mesh, once the daemon joined it.
pub struct MeshPairing {
    place: MeshPlace,
}

impl MeshPairing {
    pub fn new(place: MeshPlace) -> Self {
        Self { place }
    }

    /// How the machine stands on `mesh`. When the machines on it cannot be read, that is written to the log, and it
    /// knows none: nobody is let in then either.
    fn state_on(mesh: Result<Mesh, OffMesh>) -> MeshState {
        let mesh = match mesh {
            Ok(mesh) => mesh,
            Err(off) => return MeshState::Off(off),
        };
        let machines = mesh.machines().list().unwrap_or_else(|error| {
            tracing::warn!(?error, "the machines this daemon trusts cannot be read");
            Vec::new()
        });
        MeshState::Joined {
            id: mesh.id().to_string(),
            machines: machines.into_iter().map(paired).collect(),
        }
    }
}

fn paired(machine: MachineEntry) -> PairedMachine {
    PairedMachine {
        name: machine.name,
        id: machine.id.to_string(),
        outbound: machine.outbound,
        inbound: machine.inbound,
    }
}

impl Pairing for MeshPairing {
    async fn state(&self) -> MeshState {
        Self::state_on(self.place.mesh())
    }

    async fn state_after(&self, seen: &MeshState) -> MeshState {
        let mut place = self.place.changes();
        loop {
            let mesh = place.borrow_and_update().clone();
            // Followed before the machines are read, so a change in between is not missed.
            let machines = mesh.as_ref().ok().map(|mesh| mesh.machines().changes());
            let state = Self::state_on(mesh);
            if state != *seen {
                return state;
            }
            let another_machine = async {
                match machines {
                    Some(mut machines) => machines.changed().await.is_ok(),
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = place.changed() => {}
                _ = another_machine => {}
            }
        }
    }

    async fn invite(&self) -> Result<Invitation, PairMachineError> {
        let mesh = self
            .place
            .mesh()
            .map_err(|error| PairMachineError::OffMesh { error })?;
        // The relay that does not answer is all that keeps a ticket from being handed out.
        let ticket = mesh.invite().await.map_err(|error| {
            tracing::warn!(?error, "no ticket was handed out");
            PairMachineError::RelaySilent
        })?;
        Ok(Invitation {
            ticket: PairingTicket::new(ticket.to_string()),
            lasts: Mesh::INVITE_LASTS,
        })
    }

    async fn add(
        &self,
        name: &MachineName,
        ticket: &PairingTicket,
    ) -> Result<PairedMachine, AddMachineError> {
        let ticket: PairTicket = ticket
            .as_str()
            .parse()
            .map_err(|_| AddMachineError::NotATicket)?;
        let mesh = self
            .place
            .mesh()
            .map_err(|error| AddMachineError::OffMesh { error })?;
        let added = mesh.pair(name.as_str(), &ticket).await;
        added.map(paired).map_err(|error| {
            tracing::warn!(?error, %name, "a machine was not added");
            add_error(&error, name)
        })
    }

    async fn list(&self) -> Result<Vec<(PairedMachine, Reach)>, ListMachinesError> {
        let mesh = self
            .place
            .mesh()
            .map_err(|error| ListMachinesError::OffMesh { error })?;
        let machines = mesh.machines().list().map_err(|error| {
            tracing::warn!(?error, "the machines this daemon trusts cannot be read");
            ListMachinesError::Unreadable {
                reason: error.to_string(),
            }
        })?;
        let asked = machines.into_iter().map(async |machine| {
            // Only a machine that this one added lets it in to be asked.
            let reach = if !machine.outbound {
                Reach::NotAsked
            } else if mesh.reaches(&machine).await {
                Reach::Answers
            } else {
                Reach::Silent
            };
            (paired(machine), reach)
        });
        Ok(futures::future::join_all(asked).await)
    }

    async fn remove(&self, name: &MachineName) -> Result<PairedMachine, RemoveMachineError> {
        let mesh = self
            .place
            .mesh()
            .map_err(|error| RemoveMachineError::OffMesh { error })?;
        let removed = mesh.machines().remove(name.as_str());
        removed.map(paired).map_err(|error| match &*error {
            NetError::UnknownMachine(_) => {
                RemoveMachineError::UnknownMachine { name: name.clone() }
            }
            other => {
                tracing::warn!(?error, %name, "a machine was not removed");
                RemoveMachineError::NotKept {
                    reason: other.to_string(),
                }
            }
        })
    }
}

/// What `error` of the mesh means for whoever adds a machine as `name`.
fn add_error(error: &NetError, name: &MachineName) -> AddMachineError {
    match error {
        NetError::Ticket => AddMachineError::NotATicket,
        NetError::OwnTicket => AddMachineError::OwnTicket,
        NetError::NameTaken(_) => AddMachineError::NameTaken { name: name.clone() },
        NetError::Unreachable | NetError::Offline => AddMachineError::Unreachable,
        NetError::Refused(refused) => AddMachineError::Refused {
            reason: refused.to_string(),
        },
        // Of these, only the file of the machines stands in the way of a machine that is added.
        NetError::Machines(_)
        | NetError::Key(_)
        | NetError::InvalidName(_)
        | NetError::UnknownMachine(_)
        | NetError::RelayUrl(_)
        | NetError::Bind => AddMachineError::NotKept {
            reason: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use komrade_net::{Identity, Machines, MeshOpts, Testnet};

    use super::*;

    const LONG_ENOUGH: Duration = Duration::from_secs(60);

    /// The machine `name` on the mesh of `testnet`, with its files in a directory of its own below `dir`.
    async fn joined(testnet: &Testnet, dir: &Path, name: &str) -> MeshPairing {
        let dir = dir.join(name);
        let mesh = testnet
            .bind(MeshOpts {
                identity: Identity::load_or_create(&dir.join("secret.key")).unwrap(),
                machines: Machines::new(dir.join("machines.toml")),
                name: name.to_owned(),
                relay_url: Some(testnet.relay_url()),
            })
            .await
            .unwrap();
        let place = MeshPlace::joining();
        place.joined(mesh);
        MeshPairing::new(place)
    }

    fn name(text: &str) -> MachineName {
        MachineName::new(text).unwrap()
    }

    fn machines(state: MeshState) -> Vec<PairedMachine> {
        match state {
            MeshState::Joined { machines, .. } => machines,
            MeshState::Off(off) => panic!("not on the mesh: {off}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn adding_a_machine_trusts_one_way_and_both_say_so_in_their_state() {
        let dir = tempfile::tempdir().unwrap();
        let testnet = Testnet::run().await;
        let laptop = joined(&testnet, dir.path(), "laptop").await;
        let devbox = joined(&testnet, dir.path(), "devbox").await;
        let alone = devbox.state().await;

        let ticket = devbox.invite().await.unwrap().ticket;
        let dev1 = name("dev1");
        let (heard, added) = tokio::join!(
            tokio::time::timeout(LONG_ENOUGH, devbox.state_after(&alone)),
            laptop.add(&dev1, &ticket),
        );

        let added = added.unwrap();
        assert!(added.outbound && !added.inbound);
        assert_eq!(machines(laptop.state().await), std::slice::from_ref(&added));
        // A machine that has much to do may not answer the first time it is asked.
        let answers = Ok(vec![(added, Reach::Answers)]);
        tokio::time::timeout(LONG_ENOUGH, async {
            while laptop.list().await != answers {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the machine that was added answers");
        let heard = machines(heard.unwrap());
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0].name, "laptop");
        assert!(heard[0].inbound && !heard[0].outbound);
        assert_eq!(
            devbox.list().await,
            Ok(vec![(heard[0].clone(), Reach::NotAsked)])
        );
        for state in [laptop.state().await, devbox.state().await] {
            assert!(!format!("{state:?}").contains(ticket.as_str()));
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_machine_that_is_not_added_leaves_nothing_behind_and_the_error_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let testnet = Testnet::run().await;
        let laptop = joined(&testnet, dir.path(), "laptop").await;
        let devbox = joined(&testnet, dir.path(), "devbox").await;
        let own = laptop.invite().await.unwrap().ticket;
        let replaced = devbox.invite().await.unwrap().ticket;
        devbox.invite().await.unwrap();

        let no_ticket = laptop.add(&name("dev1"), &PairingTicket::new("dev1")).await;
        let to_itself = laptop.add(&name("dev1"), &own).await;
        let refused = laptop.add(&name("dev1"), &replaced).await;
        let removed = laptop.remove(&name("dev1")).await;

        assert_eq!(no_ticket, Err(AddMachineError::NotATicket));
        assert_eq!(to_itself, Err(AddMachineError::OwnTicket));
        assert!(matches!(refused, Err(AddMachineError::Refused { .. })));
        assert_eq!(
            removed,
            Err(RemoveMachineError::UnknownMachine { name: name("dev1") })
        );
        assert_eq!(machines(laptop.state().await), []);
    }

    #[tokio::test]
    async fn a_daemon_that_cannot_join_says_so_once_it_knows_and_refuses_from_then_on() {
        let place = MeshPlace::joining();
        let pairing = MeshPairing::new(place.clone());
        let off = OffMesh::NotJoined {
            reason: "no endpoint".to_owned(),
        };
        let joining = pairing.state().await;
        assert_eq!(joining, MeshState::Off(OffMesh::Joining));

        let (heard, ()) = tokio::join!(
            tokio::time::timeout(LONG_ENOUGH, pairing.state_after(&joining)),
            async { place.not_joined("no endpoint".to_owned()) }
        );

        assert_eq!(heard, Ok(MeshState::Off(off.clone())));
        assert_eq!(
            pairing.invite().await,
            Err(PairMachineError::OffMesh { error: off })
        );
    }
}
