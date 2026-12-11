//! The archive context: the one place that says what a komrade keeps.
//!
//! The archive of a daemon is where komrade keeps what it must not lose.
//! Each feature declares the stores it needs as one trait of its own, next to its logic: review's is
//! [`ReviewStores`], and the fleet's [`FleetStores`]. [`ArchiveContext`] requires the stores trait of every feature,
//! so a context that lacks a store does not compile.
//!
//! | Part | Where |
//! |---|---|
//! | A store contract, and the stores of one feature as one trait | The sans-IO crate of the feature: `komrade_review`, `komrade_fleet`. |
//! | The archive context | Here. |
//! | An implementation | `komrade_archive_sqlite` for one database, `komrade_review_memory` and `komrade_fleet`'s feature `memory` for memory. |
//! | The choice | The binary, which writes the context once and names the concrete stores there. |
//!
//! A feature is handed the context as its own stores trait, so it sees its own stores, and no other feature's.
//! Review's was the first, and the fleet's the second.
//!
//! This crate holds no store, no logic and no implementation.

use komrade_fleet::FleetStores;
use komrade_review::ReviewStores;

/// Everything a komrade keeps, as one type: the stores of every feature.
///
/// Whoever puts a daemon together writes the context once, and names the concrete stores there:
/// the stores of a database, or stores in memory.
/// A feature takes it by its own stores trait, and cannot tell which stores it works with.
///
/// ```
/// use komrade_archive::ArchiveContext;
/// use komrade_fleet::{DirectoryStore, FleetStores};
/// use komrade_review::{ChangeMarksStore, KnownPullRequestsStore, ReviewStores};
///
/// /// The context of a daemon: the stores it was started with.
/// struct Started<K, M, D> {
///     known_pull_requests: K,
///     change_marks: M,
///     directory: D,
/// }
///
/// impl<K: KnownPullRequestsStore, M: ChangeMarksStore, D: DirectoryStore> ReviewStores for Started<K, M, D> {
///     type KnownPullRequestsStore = K;
///     type ChangeMarksStore = M;
///
///     fn known_pull_requests(&self) -> &K {
///         &self.known_pull_requests
///     }
///
///     fn change_marks(&self) -> &M {
///         &self.change_marks
///     }
/// }
///
/// impl<K: KnownPullRequestsStore, M: ChangeMarksStore, D: DirectoryStore> FleetStores for Started<K, M, D> {
///     type DirectoryStore = D;
///
///     fn directory(&self) -> &D {
///         &self.directory
///     }
/// }
///
/// impl<K: KnownPullRequestsStore, M: ChangeMarksStore, D: DirectoryStore> ArchiveContext for Started<K, M, D> {}
/// ```
pub trait ArchiveContext: ReviewStores + FleetStores {}
