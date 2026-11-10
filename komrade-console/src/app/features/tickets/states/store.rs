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

use dioxus::prelude::*;
use komrade_api_client::{
    ApiClient, CreateIssueRequest, DeleteIssueOptions, Event, IssueSummary, PhaseId,
};

use crate::app::core::client::use_api_client;
use crate::app::core::events::use_console_events;
use crate::app::features::tickets::{Ticket, TicketId};

/// Shared, reactive access to all board tickets.
#[derive(Clone)]
pub struct TicketsStore {
    tickets: Store<HashMap<TicketId, Ticket>>,
    client: ApiClient,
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

    /// Delete a ticket's issue via the API, cleaning up per `options`.
    ///
    /// The card shows it is being deleted, then disappears, as the resulting
    /// `IssueDeleted` events arrive.
    pub fn remove(&self, id: &TicketId, options: DeleteIssueOptions) {
        let client = self.client.clone();
        let number = id.0;
        spawn(async move {
            let _ = client.issues().delete(number, options).await;
        });
    }

    /// Move a ticket's issue into a different phase (drag-drop) via the API.
    ///
    /// The server decides whether the issue is enabled there (auto-play); the
    /// card updates when the resulting `IssueMoved` event arrives.
    pub fn move_to(&self, id: &TicketId, phase: PhaseId) {
        let client = self.client.clone();
        let number = id.0;
        spawn(async move {
            let _ = client.issues().move_to(number, phase).await;
        });
    }

    /// Enable or disable a ticket's issue via the API.
    pub fn set_enabled(&self, id: &TicketId, enabled: bool) {
        let client = self.client.clone();
        let number = id.0;
        spawn(async move {
            let issues = client.issues();
            let _ = if enabled {
                issues.enable(number).await
            } else {
                issues.disable(number).await
            };
        });
    }

    /// Create a ticket via the API.
    ///
    /// The card is inserted when the resulting `IssueCreated` event arrives
    /// over SSE — no local insert here.
    pub fn create(&self, title: String, description: String, phase: PhaseId) {
        let request = CreateIssueRequest {
            title,
            description,
            phase: Some(phase),
        };
        let client = self.client.clone();
        spawn(async move {
            let _ = client.issues().create(&request).await;
        });
    }
}

/// Install the [`TicketsStore`] into context and load issues from the API.
pub fn use_tickets_store_provider() {
    let mut tickets = use_store(HashMap::new);
    let client = use_api_client();
    use_context_provider(|| TicketsStore {
        tickets,
        client: client.clone(),
    });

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

    use_console_events(move |event| match event {
        Event::IssueCreated {
            number,
            phase,
            title,
            description,
            enabled,
        } => {
            let ticket = Ticket::new(IssueSummary {
                number,
                phase,
                title,
                description,
                enabled,
                deleted: false,
            });
            tickets.write().insert(ticket.id.clone(), ticket);
        }
        Event::IssueMoved {
            number,
            phase,
            enabled,
        } => {
            if let Some(mut ticket) = tickets.get(TicketId(number)) {
                let mut ticket = ticket.write();
                ticket.issue.phase = phase;
                ticket.issue.enabled = enabled;
            }
        }
        Event::IssueEnabledChanged { number, enabled } => {
            if let Some(mut ticket) = tickets.get(TicketId(number)) {
                ticket.write().issue.enabled = enabled;
            }
        }
        Event::IssueDeleted { number, removed } => {
            let id = TicketId(number);
            if removed {
                tickets.write().remove(&id);
            } else if let Some(ticket) = tickets.write().get_mut(&id) {
                ticket.issue.deleted = true;
            }
        }
        Event::SessionRemoved { .. } | Event::OverviewChanged => {}
    });
}

/// Access the shared [`TicketsStore`].
pub fn use_tickets_store() -> TicketsStore {
    use_context::<TicketsStore>()
}
