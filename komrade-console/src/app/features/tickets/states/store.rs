//! Reactive store of all board tickets, keyed by ticket id.
//!
//! Tickets live in a `HashMap<TicketId, Ticket>` so find/remove/update by id is
//! cheap and unambiguous — the map is *storage*, not order. Card order is a lane
//! concern (the lane sorts by a field), never a side effect of the map.
//!
//! Each ticket wraps the issue fetched from the api plus its derived board
//! state. Reads clone plain values out; mutations go through the keyed value
//! store so only that ticket's subscribers re-render.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use dioxus::prelude::*;
use komrade_api_client::{IssueSummary, PhaseId};

use crate::app::core::client::use_api_client;
use crate::app::features::tickets::{IssueNumber, Ticket, TicketId, TicketState};

/// Shared, reactive access to all board tickets.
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
            .filter(|ticket| &ticket.issue.phase == phase)
            .collect()
    }

    /// A clone of one ticket, if present.
    pub fn get(&self, id: &TicketId) -> Option<Ticket> {
        self.tickets.get(id.clone()).map(|ticket| ticket.cloned())
    }

    /// Create a new ticket (and its issue) in `phase` and return its id.
    ///
    /// The issue number is minted locally here only because creation is not yet
    /// wired through the daemon; once it is, the issue domain assigns the number.
    pub fn add(&self, title: String, description: String, phase: PhaseId) -> TicketId {
        let ticket = Ticket::new(IssueSummary {
            number: next_number(),
            phase,
            title,
            description,
        });
        let id = ticket.id.clone();
        let mut tickets = self.tickets;
        tickets.insert(id.clone(), ticket);
        id
    }

    /// Delete a ticket.
    pub fn remove(&self, id: &TicketId) {
        let mut tickets = self.tickets;
        tickets.remove(id);
    }

    /// Move a ticket's issue into a different phase (drag-drop).
    pub fn move_to(&self, id: &TicketId, phase: PhaseId) {
        if let Some(mut ticket) = self.tickets.get(id.clone()) {
            ticket.write().issue.phase = phase;
        }
    }

    /// Set a ticket's mock run-state (play/pause).
    pub fn set_state(&self, id: &TicketId, state: TicketState) {
        if let Some(mut ticket) = self.tickets.get(id.clone()) {
            ticket.write().state = state;
        }
    }
}

/// Install the [`TicketsStore`] into context and load issues from the API.
pub fn use_tickets_store_provider() {
    let tickets = use_store(HashMap::new);
    use_context_provider(|| TicketsStore { tickets });

    let client = use_api_client();
    use_future(move || {
        let client = client.clone();
        let mut tickets = tickets;
        async move {
            if let Ok(response) = client.issues().list().await {
                let map = response
                    .issues
                    .into_iter()
                    .map(|issue| {
                        let ticket = Ticket::new(issue);
                        (ticket.id.clone(), ticket)
                    })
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

/// Monotonic issue-number source for issues created at runtime.
///
/// Starts high so runtime numbers don't collide with the seeded ones. A
/// stopgap until issue creation runs through the daemon and the domain assigns
/// the number.
fn next_number() -> IssueNumber {
    static COUNTER: AtomicU64 = AtomicU64::new(1000);
    IssueNumber::from(COUNTER.fetch_add(1, Ordering::Relaxed))
}
