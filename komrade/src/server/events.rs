use komrade_api_spec::Event;
use tokio::sync::broadcast;

/// In-process fan-out of [`Event`]s to connected SSE clients.
#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<Event>,
}

impl Default for EventBus {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(256);
        Self { sender }
    }
}

impl EventBus {
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribe to the stream (one receiver per SSE connection).
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.sender.subscribe()
    }

    /// Publish an event; dropped if there are no subscribers.
    pub fn emit(&self, event: Event) {
        let _ = self.sender.send(event);
    }
}

/// Bridges a usecase [`Event`](komrade_usecase::Event) onto the wire [`Event`]
/// and emits it on an [`EventBus`].
pub struct EventBusSink {
    bus: EventBus,
}

impl EventBusSink {
    /// Publish usecase events onto `bus`.
    pub fn new(bus: EventBus) -> Self {
        Self { bus }
    }
}

impl komrade_usecase::EventSink for EventBusSink {
    fn publish<E: komrade_usecase::Event>(&self, event: &E) {
        let mut value = serde_json::to_value(event).expect("usecase event serializes");
        if let serde_json::Value::Object(map) = &mut value {
            map.insert(
                "type".into(),
                serde_json::Value::String(E::KIND.to_string()),
            );
        }
        match serde_json::from_value::<Event>(value) {
            Ok(wire) => self.bus.emit(wire),
            Err(e) => tracing::error!("usecase event '{}' has no wire mapping: {e}", E::KIND),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_api_spec::{IssueNumber, IssueTitle, PhaseId};
    use komrade_usecase::{EventSink, IssueCreatedEvent};

    /// The generic KIND + serialized-fields bridge must land a usecase event on
    /// the exact wire `Event` variant. If the shapes ever drift the sink would
    /// silently log-and-drop, so this pins the round-trip.
    #[test]
    fn usecase_event_bridges_to_the_wire_event() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();

        EventBusSink::new(bus).publish(&IssueCreatedEvent {
            number: IssueNumber::from(7),
            phase: PhaseId::from("backlog"),
            title: IssueTitle::new("Add dark mode").unwrap(),
            description: "Respect the system preference.".into(),
        });

        assert_eq!(
            rx.try_recv().unwrap(),
            Event::IssueCreated {
                number: IssueNumber::from(7),
                phase: PhaseId::from("backlog"),
                title: IssueTitle::new("Add dark mode").unwrap(),
                description: "Respect the system preference.".into(),
            }
        );
    }
}
