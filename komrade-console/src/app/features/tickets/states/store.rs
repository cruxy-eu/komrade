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

use crate::app::features::tickets::{Ticket, TicketId, TicketState};
use crate::app::features::workflow::PhaseId;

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

/// Install the [`TicketsStore`] into context. Call once, high up.
pub fn use_tickets_store_provider() {
    let tickets = use_store(seed_tickets);
    use_context_provider(|| TicketsStore { tickets });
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

/// A few sample tickets so the board isn't empty on first load.
fn seed_tickets() -> HashMap<TicketId, Ticket> {
    let seed = |id: &str, phase: &str, title: &str, description: &str| {
        (
            TicketId::from(id),
            Ticket {
                id: TicketId::from(id),
                phase: PhaseId::new(phase),
                title: title.into(),
                description: description.into(),
                state: TicketState::Idle,
            },
        )
    };

    HashMap::from([
        seed(
            "seed-1",
            "backlog",
            "Add dark mode toggle",
            "Persist the choice and respect the system preference.",
        ),
        seed(
            "seed-2",
            "ready",
            "Rename branch helper",
            "Derive a short branch name from the ticket description.",
        ),
        seed(
            "seed-3",
            "coding",
            "Wire session start endpoint",
            "Expose POST /sessions over the daemon so the console can start work.",
        ),
        seed(
            "seed-4",
            "testing",
            "Cover the worktree prune path",
            "Add an integration test for pruning stale worktrees.",
        ),
    ])
}
