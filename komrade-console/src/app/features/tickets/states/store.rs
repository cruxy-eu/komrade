//! Reactive store of all tickets, keyed by id.
//!
//! Tickets live in a `HashMap<TicketId, Ticket>` so find/remove/update by id is
//! cheap and unambiguous — the map is *storage*, not order. Card order is a lane
//! concern (the lane sorts by a ticket field), never a side effect of the map.
//!
//! Reads clone plain values out of the store; mutations go through the keyed
//! value store so only that ticket's subscribers re-render.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use dioxus::prelude::*;
use komrade_api_client::PhaseId;

use crate::app::core::client::use_api_client;
use crate::app::features::tickets::{Ticket, TicketId, TicketState};

/// Shared, reactive access to all tickets.
#[derive(Clone, Copy)]
pub struct TicketsStore {
    tickets: Store<HashMap<TicketId, Ticket>>,
}

impl TicketsStore {
    /// Clones of every ticket in `phase`. Unordered — the caller (a lane) sorts.
    pub fn in_phase(&self, phase: &PhaseId) -> Vec<Ticket> {
        self.tickets
            .iter()
            .map(|(_, ticket)| ticket.cloned())
            .filter(|ticket| &ticket.phase == phase)
            .collect()
    }

    /// A clone of one ticket, if present.
    pub fn get(&self, id: &TicketId) -> Option<Ticket> {
        self.tickets.get(id.clone()).map(|ticket| ticket.cloned())
    }

    /// Create a new ticket in `phase` and return its id.
    pub fn add(&self, title: String, description: String, phase: PhaseId) -> TicketId {
        let id = next_ticket_id();
        let mut tickets = self.tickets;
        tickets.insert(
            id.clone(),
            Ticket {
                id: id.clone(),
                phase,
                title,
                description,
                state: TicketState::Idle,
            },
        );
        id
    }

    /// Delete a ticket.
    pub fn remove(&self, id: &TicketId) {
        let mut tickets = self.tickets;
        tickets.remove(id);
    }

    /// Move a ticket into a different phase (drag-drop).
    pub fn move_to(&self, id: &TicketId, phase: PhaseId) {
        if let Some(mut ticket) = self.tickets.get(id.clone()) {
            ticket.write().phase = phase;
        }
    }

    /// Set a ticket's mock run-state (play/pause).
    pub fn set_state(&self, id: &TicketId, state: TicketState) {
        if let Some(mut ticket) = self.tickets.get(id.clone()) {
            ticket.write().state = state;
        }
    }
}

/// Install the [`TicketsStore`] into context and load tickets from the API.
pub fn use_tickets_store_provider() {
    let tickets = use_store(HashMap::new);
    use_context_provider(|| TicketsStore { tickets });

    let client = use_api_client();
    use_future(move || {
        let client = client.clone();
        let mut tickets = tickets;
        async move {
            if let Ok(response) = client.tickets().list().await {
                let map = response
                    .tickets
                    .into_iter()
                    .map(|t| (t.id.clone(), t))
                    .collect();
                *tickets.write() = map;
            }
        }
    });
}

/// Access the shared [`TicketsStore`].
pub fn use_tickets_store() -> TicketsStore {
    use_context::<TicketsStore>()
}

/// Monotonic id source for tickets created at runtime.
fn next_ticket_id() -> TicketId {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    TicketId::from(format!("new-{}", COUNTER.fetch_add(1, Ordering::Relaxed)))
}
