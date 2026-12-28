//! The archive context: the one place that says what a komrade keeps.
//!
//! The archive of a daemon is where komrade keeps what it must not lose.
//! Each feature declares the stores it needs as one trait of its own, next to its logic: review's is
//! [`ReviewStores`], the fleet's [`FleetStores`], that of workspaces [`WorkspaceStores`], and that of the sessions
//! [`SessionStores`]. [`ArchiveContext`] requires the stores trait of every feature, so a context that lacks a store does
//! not compile.
//!
//! | Part | Where |
//! |---|---|
//! | A store contract, and the stores of one feature as one trait | The sans-IO crate of the feature: `komrade_review`, `komrade_fleet`, `komrade_workspaces`, `komrade_session`. |
//! | The archive context | Here. |
//! | An implementation | `komrade_archive_sqlite` for one database, `komrade_review_memory` and the feature `memory` of `komrade_fleet`, `komrade_workspaces` and `komrade_session` for memory. |
//! | The choice | The binary, which writes the context once and names the concrete stores there. |
//!
//! A feature is handed the context as its own stores trait, so it sees its own stores, and no other feature's.
//!
//! This crate holds no store, no logic and no implementation.

use komrade_fleet::FleetStores;
use komrade_review::ReviewStores;
use komrade_session::SessionStores;
use komrade_workspaces::WorkspaceStores;

/// Everything a komrade keeps, as one type: the stores of every feature.
///
/// Whoever puts a daemon together writes the context once, and names the concrete stores there:
/// the stores of a database, or stores in memory.
/// A feature takes it by its own stores trait, and cannot tell which stores it works with.
///
/// ```
/// use komrade_archive::ArchiveContext;
/// use komrade_fleet::{DirectoryStore, FleetStores, PollingStore};
/// use komrade_review::{ChangeMarksStore, KnownPullRequestsStore, ReviewStores};
/// use komrade_session::{SessionStore, SessionStores};
/// use komrade_workspaces::{LayoutStore, WorkspaceStore, WorkspaceStores};
///
/// /// The context of a daemon: the stores it was started with.
/// struct Started<K, M, D, P, W, L, S> {
///     known_pull_requests: K,
///     change_marks: M,
///     directory: D,
///     polling: P,
///     workspaces: W,
///     layouts: L,
///     sessions: S,
/// }
///
/// impl<K: KnownPullRequestsStore, M: ChangeMarksStore, D: Send + Sync,
///     P: Send + Sync, W: Send + Sync, L: Send + Sync, S: Send + Sync> ReviewStores
///     for Started<K, M, D, P, W, L, S>
/// {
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
/// impl<K: Send + Sync, M: Send + Sync, D: DirectoryStore,
///     P: PollingStore, W: Send + Sync, L: Send + Sync, S: Send + Sync> FleetStores
///     for Started<K, M, D, P, W, L, S>
/// {
///     type DirectoryStore = D;
///     type PollingStore = P;
///
///     fn directory(&self) -> &D {
///         &self.directory
///     }
///
///     fn polling(&self) -> &P {
///         &self.polling
///     }
/// }
///
/// impl<K: Send + Sync, M: Send + Sync, D: Send + Sync,
///     P: Send + Sync, W: WorkspaceStore, L: LayoutStore, S: Send + Sync> WorkspaceStores
///     for Started<K, M, D, P, W, L, S>
/// {
///     type WorkspaceStore = W;
///     type LayoutStore = L;
///
///     fn workspaces(&self) -> &W {
///         &self.workspaces
///     }
///
///     fn layouts(&self) -> &L {
///         &self.layouts
///     }
/// }
///
/// impl<K: Send + Sync, M: Send + Sync, D: Send + Sync,
///     P: Send + Sync, W: Send + Sync, L: Send + Sync, S: SessionStore> SessionStores
///     for Started<K, M, D, P, W, L, S>
/// {
///     type SessionStore = S;
///
///     fn sessions(&self) -> &S {
///         &self.sessions
///     }
/// }
///
/// impl<K: KnownPullRequestsStore, M: ChangeMarksStore, D: DirectoryStore,
///     P: PollingStore, W: WorkspaceStore, L: LayoutStore, S: SessionStore>
///     ArchiveContext for Started<K, M, D, P, W, L, S>
/// {
/// }
/// ```
pub trait ArchiveContext: ReviewStores + FleetStores + WorkspaceStores + SessionStores {}
