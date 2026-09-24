use komrade_api_spec::Event;

use crate::convert;
use komrade_factory::UseCaseEvent;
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

impl komrade_factory::EventSink for EventBusSink {
    fn publish(&self, event: UseCaseEvent) {
        if let Some(event) = wire_event(event) {
            self.bus.emit(event);
        }
    }
}

/// The total usecase→wire event mapping. The `match` is exhaustive, so a new
/// [`UseCaseEvent`] variant fails to compile until it is mapped here; `None`
/// for events the UI has no use for.
fn wire_event(event: UseCaseEvent) -> Option<Event> {
    let event = match event {
        UseCaseEvent::IssueCreated(e) => Event::IssueCreated {
            number: convert::issue_number(e.number),
            phase: convert::phase_id(e.phase),
            title: convert::issue_title(e.title),
            description: e.description,
            enabled: e.enabled,
        },
        UseCaseEvent::IssueMoved(e) => Event::IssueMoved {
            number: convert::issue_number(e.number),
            phase: convert::phase_id(e.phase),
            enabled: e.enabled,
        },
        UseCaseEvent::IssueEnabledChanged(e) => Event::IssueEnabledChanged {
            number: convert::issue_number(e.number),
            enabled: e.enabled,
        },
        UseCaseEvent::IssueDeleted(e) => Event::IssueDeleted {
            number: convert::issue_number(e.number),
            removed: e.removed,
        },
        UseCaseEvent::FinalizerRemoved(e) if e.removed => Event::IssueDeleted {
            number: convert::issue_number(e.number),
            removed: true,
        },
        UseCaseEvent::FinalizerAdded(_) | UseCaseEvent::FinalizerRemoved(_) => return None,
    };
    Some(event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_api_spec as wire;
    use komrade_factory::{EventSink, IssueCreatedEvent};
    use komrade_issue::{IssueNumber, IssueTitle};
    use komrade_workflow::PhaseId;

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
                enabled: false,
            }
            .into(),
        );

        assert_eq!(
            rx.try_recv().unwrap(),
            Event::IssueCreated {
                number: wire::IssueNumber::from(7),
                phase: wire::PhaseId::from("backlog"),
                title: wire::IssueTitle::new("Add dark mode").unwrap(),
                description: "Respect the system preference.".into(),
                enabled: false,
            }
        );
    }

    #[test]
    fn deletion_reaches_the_wire_only_when_the_ui_needs_it() {
        use komrade_factory::{FinalizerAddedEvent, FinalizerRemovedEvent, IssueDeletedEvent};
        use komrade_issue::finalizers;

        let number = IssueNumber::from(7);
        let wire_number = wire::IssueNumber::from(7);
        assert_eq!(
            wire_event(
                IssueDeletedEvent {
                    number,
                    removed: false
                }
                .into()
            ),
            Some(Event::IssueDeleted {
                number: wire_number,
                removed: false
            })
        );
        assert_eq!(
            wire_event(
                FinalizerRemovedEvent {
                    number,
                    finalizer: finalizers::session(),
                    removed: true,
                }
                .into()
            ),
            Some(Event::IssueDeleted {
                number: wire_number,
                removed: true
            })
        );
        assert_eq!(
            wire_event(
                FinalizerAddedEvent {
                    number,
                    finalizer: finalizers::session(),
                }
                .into()
            ),
            None
        );
    }
}
