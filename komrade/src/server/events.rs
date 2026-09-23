use komrade_api_spec::Event;
use komrade_usecase::UseCaseEvent;
use tokio::sync::broadcast;

/// In-process fan-out of [`Event`]s to connected SSE clients.
///
/// Delivery is best-effort and in-memory: an event with no subscriber is
/// dropped, and nothing is replayed. This bus notifies UIs; automation that
/// must run has to be driven from durable committed state instead.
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

/// Bridges [`UseCaseEvent`]s onto the wire [`Event`] and emits them on an
/// [`EventBus`].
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
    fn publish(&self, event: UseCaseEvent) {
        self.bus.emit(wire_event(event));
    }
}

/// The total usecase→wire event mapping. The `match` is exhaustive, so a new
/// [`UseCaseEvent`] variant fails to compile until it is mapped here.
fn wire_event(event: UseCaseEvent) -> Event {
    match event {
        UseCaseEvent::IssueCreated(e) => Event::IssueCreated {
            number: e.number,
            phase: e.phase,
            title: e.title,
            description: e.description,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_api_spec::{IssueNumber, IssueTitle, PhaseId};
    use komrade_usecase::{EventSink, IssueCreatedEvent};

    /// Pins the field mapping of the usecase→wire bridge (the compiler already
    /// guarantees every variant is mapped).
    #[test]
    fn usecase_event_bridges_to_the_wire_event() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();

        EventBusSink::new(bus).publish(
            IssueCreatedEvent {
                number: IssueNumber::from(7),
                phase: PhaseId::from("backlog"),
                title: IssueTitle::new("Add dark mode").unwrap(),
                description: "Respect the system preference.".into(),
            }
            .into(),
        );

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
