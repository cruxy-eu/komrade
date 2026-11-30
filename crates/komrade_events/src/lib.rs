//! The seam of the event bus, and the bus in memory.
//!
//! `docs/specs/architecture/events.md` describes the bus: features state what happened in them as events,
//! and the composition root puts them on a bus and routes them to the features that react.
//! This crate knows no event: each feature's events are an enum of the feature's own crate,
//! and the bus carries whatever the composition root makes of them.
//!
//! | Type | Is |
//! |---|---|
//! | [`Bus`], [`Subscription`] | The contract of a bus: putting an event on it, and taking every event from it. |
//! | [`MemoryBus`] | The bus in memory, inside one process. |
//! | [`BusError`], [`ReceiveError`] | Why a bus took no event or gave no subscription, and why a subscription gave no event. |
//!
//! A bus on Redis or on Kafka is another implementation of [`Bus`], in a crate of its own, and no feature changes.
//!
//! ```
//! use komrade_events::{Bus, MemoryBus, Subscription};
//!
//! # tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
//! let bus = MemoryBus::default();
//! let mut subscription = bus.subscribe().await?;
//! bus.publish("checkouts changed").await?;
//! assert_eq!(subscription.next().await?, "checkouts changed");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! # }).unwrap();
//! ```

mod memory;

pub use memory::{MemoryBus, MemorySubscription};

/// A bus that carries events of one type, from whoever publishes to every subscription.
///
/// It keeps nothing: an event that no subscription took is gone,
/// and a subscription gets the events that were published after it was made.
pub trait Bus: Send + Sync + 'static {
    /// What the bus carries: the composition root's enum of the events of every feature.
    type Event: Clone + Send + 'static;
    type Subscription: Subscription<Event = Self::Event>;

    /// Puts `event` on the bus, for every subscription there is now. It does not wait for a subscription to take it.
    fn publish(&self, event: Self::Event)
    -> impl Future<Output = exn::Result<(), BusError>> + Send;

    /// A subscription to every event that is published from now on.
    fn subscribe(&self) -> impl Future<Output = exn::Result<Self::Subscription, BusError>> + Send;
}

/// Every event of a bus from the moment it was made, in the order in which they were published.
pub trait Subscription: Send + 'static {
    type Event;

    /// The next event. Waits until there is one.
    ///
    /// After [`ReceiveError::Missed`] the subscription goes on with the next event.
    fn next(&mut self) -> impl Future<Output = exn::Result<Self::Event, ReceiveError>> + Send;
}

/// Why a bus took no event, or gave no subscription.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BusError {
    /// The bus cannot be reached.
    #[error("the event bus cannot be reached")]
    Unreachable,
}

/// Why a subscription gave no event.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReceiveError {
    /// The subscription fell behind, and this many events went by without it. It goes on with the next one.
    #[error("{events} events went by while the subscription fell behind")]
    Missed { events: u64 },
    /// The bus is gone, and no event comes any more.
    #[error("the event bus is gone")]
    Ended,
}
