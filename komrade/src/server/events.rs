use komrade_api_spec::ConsoleEvent;
use tokio::sync::broadcast;

/// In-process fan-out of [`ConsoleEvent`]s to connected SSE clients.
#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<ConsoleEvent>,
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
    pub fn subscribe(&self) -> broadcast::Receiver<ConsoleEvent> {
        self.sender.subscribe()
    }

    /// Publish an event; dropped if there are no subscribers.
    pub fn emit(&self, event: ConsoleEvent) {
        let _ = self.sender.send(event);
    }
}
