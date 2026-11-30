//! What an implementation in memory has yet to hand over, in order.

use tokio::sync::{Mutex, mpsc};

/// The values that wait for `next`, in the order in which they were pushed.
pub(crate) struct Queue<T> {
    sender: mpsc::UnboundedSender<T>,
    receiver: Mutex<mpsc::UnboundedReceiver<T>>,
}

impl<T> Queue<T> {
    pub(crate) fn new() -> Self {
        let (sender, receiver) = mpsc::unbounded_channel();
        Self {
            sender,
            receiver: Mutex::new(receiver),
        }
    }

    pub(crate) fn push(&self, value: T) {
        // The queue holds its own receiver, so it is open.
        let _ = self.sender.send(value);
    }

    /// The next value. Waits until there is one.
    pub(crate) async fn next(&self) -> T {
        let mut receiver = self.receiver.lock().await;
        match receiver.recv().await {
            Some(value) => value,
            // The queue holds its own sender, so the channel never ends.
            None => std::future::pending().await,
        }
    }
}
