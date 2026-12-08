//! The workspace context: the one place that says what a komrade keeps.
//!
//! The workspace of a daemon is where komrade keeps what it must not lose.
//! Each feature declares the stores it needs as one trait of its own, next to its logic: review's is
//! [`ReviewStores`]. [`WorkspaceContext`] requires the stores trait of every feature,
//! so a context that lacks a store does not compile.
//!
//! | Part | Where |
//! |---|---|
//! | A store contract, and the stores of one feature as one trait | The sans-IO crate of the feature: `komrade_review`. |
//! | The workspace context | Here. |
//! | An implementation | `komrade_workspace_sqlite` for one database, `komrade_review_memory` for memory. |
//! | The choice | The binary, which writes the context once and names the concrete stores there. |
//!
//! A feature is handed the context as its own stores trait, so it sees its own stores, and no other feature's.
//! Review's is the first; the factory's joins it later.
//!
//! This crate holds no store, no logic and no implementation.

use komrade_review::ReviewStores;

/// Everything a komrade keeps, as one type: the stores of every feature.
///
/// Whoever puts a daemon together writes the context once, and names the concrete stores there:
/// the stores of a database, or stores in memory.
/// A feature takes it by its own stores trait, and cannot tell which stores it works with.
///
/// ```
/// use komrade_review::{ChangeMarksStore, KnownPullRequestsStore, ReviewStores};
/// use komrade_workspace::WorkspaceContext;
///
/// /// The context of a daemon: the stores it was started with.
/// struct Started<K, M> {
///     known_pull_requests: K,
///     change_marks: M,
/// }
///
/// impl<K: KnownPullRequestsStore, M: ChangeMarksStore> ReviewStores for Started<K, M> {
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
/// impl<K: KnownPullRequestsStore, M: ChangeMarksStore> WorkspaceContext for Started<K, M> {}
/// ```
pub trait WorkspaceContext: ReviewStores {}
