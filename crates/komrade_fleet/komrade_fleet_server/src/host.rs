//! What the fleet does without its directory: pairing with other machines, and changing what the daemon polls.
//!
//! Pairing waits for another machine, so it is done where the operation came in, and never on the task that owns the
//! directory.

use std::pin::Pin;
use std::sync::Arc;

use komrade_control_server::Reply;
use komrade_fleet::{DaemonHealth, Pairing};
use komrade_fleet_api::{AddMachine, ChangePolling, ListMachines, PairMachine, RemoveMachine};

use crate::FleetContext;
use crate::wire::{self, HostRequest};

/// The machine and the daemon of a [`FleetContext`], of whichever type.
pub(crate) trait Host: Send + Sync {
    fn carry_out(&self, request: HostRequest) -> Pin<Box<dyn Future<Output = Reply> + Send + '_>>;
}

pub(crate) struct ContextHost<C>(pub(crate) Arc<C>);

impl<C: FleetContext> Host for ContextHost<C> {
    fn carry_out(&self, request: HostRequest) -> Pin<Box<dyn Future<Output = Reply> + Send + '_>> {
        Box::pin(async move {
            let pairing = self.0.pairing();
            match request {
                HostRequest::Pair => Reply::of::<PairMachine>(
                    pairing
                        .invite()
                        .await
                        .map(wire::invitation)
                        .map_err(wire::pair_error),
                ),
                HostRequest::Add { name, ticket } => Reply::of::<AddMachine>(
                    pairing
                        .add(&name, &ticket)
                        .await
                        .map(wire::paired_machine)
                        .map_err(wire::add_error),
                ),
                HostRequest::List => Reply::of::<ListMachines>(
                    pairing
                        .list()
                        .await
                        .map(|machines| machines.into_iter().map(wire::listed_machine).collect())
                        .map_err(wire::list_error),
                ),
                HostRequest::Remove { name } => Reply::of::<RemoveMachine>(
                    pairing
                        .remove(&name)
                        .await
                        .map(wire::paired_machine)
                        .map_err(wire::remove_machine_error),
                ),
                HostRequest::ChangePolling(change) => {
                    let health = self.0.health().change_polling(change).await;
                    Reply::of::<ChangePolling>(Ok(wire::health(health)))
                }
            }
        })
    }
}
