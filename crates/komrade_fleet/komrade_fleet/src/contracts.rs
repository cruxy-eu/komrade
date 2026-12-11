//! What the fleet needs from outside: a store for its directory.
//!
//! The core calls none of it: it says what to save in its outputs, and the edge saves it.

use crate::directory::FleetDirectory;

/// Where a daemon keeps its copy of the fleet directory, whole.
pub trait DirectoryStore: Send + Sync {
    /// The directory that was kept, or `None` when none ever was: the daemon starts for the first time.
    ///
    /// # Errors
    ///
    /// [`DirectoryStoreError`] when what was kept cannot be read, also when it is no directory that this build
    /// reads: a store never takes a directory it cannot read for none, so a first start never replaces it.
    fn load(
        &self,
    ) -> impl Future<Output = Result<Option<FleetDirectory>, DirectoryStoreError>> + Send;

    /// Keeps `directory`, in place of the one that was kept.
    fn save(
        &self,
        directory: &FleetDirectory,
    ) -> impl Future<Output = Result<(), DirectoryStoreError>> + Send;
}

/// Why the directory was not read or written where it is kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the fleet directory could not be read or written where it is kept: {reason}")]
pub struct DirectoryStoreError {
    pub reason: String,
}

/// Every store of the fleet, as one trait: what the fleet keeps in a daemon's archive.
pub trait FleetStores: Send + Sync + 'static {
    type DirectoryStore: DirectoryStore;

    fn directory(&self) -> &Self::DirectoryStore;
}
