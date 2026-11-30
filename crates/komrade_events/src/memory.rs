//! The bus in memory: every subscription has a queue of its own, as long as the bus's capacity.

use std::num::NonZeroUsize;

use exn::Exn;
use tokio::sync::broadcast;

use crate::{Bus, BusError, ReceiveError, Subscription};

/// The bus in memory, inside one process. A clone is the same bus.
///
/// Publishing never waits: a subscription that falls further behind than the capacity misses the oldest events,
/// and learns so from [`ReceiveError::Missed`].
#[derive(Debug)]
pub struct MemoryBus<E> {
    sender: broadcast::Sender<E>,
}

impl<E: Clone + Send + 'static> MemoryBus<E> {
    /// How many events a subscription holds until it falls behind, unless someone says otherwise.
    pub const DEFAULT_CAPACITY: NonZeroUsize = NonZeroUsize::new(1024).unwrap();

    /// A bus on which a subscription holds as many as `capacity` events that it has not taken.
    pub fn new(capacity: NonZeroUsize) -> Self {
        Self {
            sender: broadcast::Sender::new(capacity.get()),
        }
    }
}

impl<E: Clone + Send + 'static> Default for MemoryBus<E> {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}

impl<E> Clone for MemoryBus<E> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
        }
    }
}

impl<E: Clone + Send + Sync + 'static> Bus for MemoryBus<E> {
    type Event = E;
    type Subscription = MemorySubscription<E>;

    async fn publish(&self, event: E) -> exn::Result<(), BusError> {
        // With no subscription the event is gone, as on any bus that keeps nothing.
        let _ = self.sender.send(event);
        Ok(())
    }

    async fn subscribe(&self) -> exn::Result<MemorySubscription<E>, BusError> {
        Ok(MemorySubscription {
            receiver: self.sender.subscribe(),
        })
    }
}

/// A subscription to a [`MemoryBus`].
#[derive(Debug)]
pub struct MemorySubscription<E> {
    receiver: broadcast::Receiver<E>,
}

impl<E: Clone + Send + 'static> Subscription for MemorySubscription<E> {
    type Event = E;

    async fn next(&mut self) -> exn::Result<E, ReceiveError> {
        self.receiver.recv().await.map_err(|error| match error {
            broadcast::error::RecvError::Lagged(events) => {
                Exn::new(ReceiveError::Missed { events })
            }
            broadcast::error::RecvError::Closed => Exn::new(ReceiveError::Ended),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_subscription_gets_every_event_in_order() {
        let bus = MemoryBus::default();
        let mut first = bus.subscribe().await.unwrap();
        let mut second = bus.subscribe().await.unwrap();

        bus.publish("one").await.unwrap();
        bus.publish("two").await.unwrap();

        for subscription in [&mut first, &mut second] {
            assert_eq!(subscription.next().await.unwrap(), "one");
            assert_eq!(subscription.next().await.unwrap(), "two");
        }
    }

    #[tokio::test]
    async fn a_subscription_gets_nothing_that_was_published_before_it() {
        let bus = MemoryBus::default();
        bus.publish("before").await.unwrap();
        let mut subscription = bus.subscribe().await.unwrap();

        bus.publish("after").await.unwrap();

        assert_eq!(subscription.next().await.unwrap(), "after");
    }

    #[tokio::test]
    async fn a_subscription_that_falls_behind_misses_the_oldest_and_goes_on() {
        let capacity = NonZeroUsize::MIN.saturating_add(1);
        let bus = MemoryBus::new(capacity);
        let mut subscription = bus.subscribe().await.unwrap();

        for event in ["one", "two", "three"] {
            bus.publish(event).await.unwrap();
        }

        assert_eq!(
            *subscription.next().await.unwrap_err(),
            ReceiveError::Missed { events: 1 }
        );
        assert_eq!(subscription.next().await.unwrap(), "two");
        assert_eq!(subscription.next().await.unwrap(), "three");
    }

    #[tokio::test]
    async fn a_subscription_of_a_bus_that_is_gone_ends() {
        let bus = MemoryBus::<&str>::default();
        let mut subscription = bus.subscribe().await.unwrap();

        drop(bus);

        assert_eq!(*subscription.next().await.unwrap_err(), ReceiveError::Ended);
    }
}
