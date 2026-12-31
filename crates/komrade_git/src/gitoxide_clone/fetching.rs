//! Which clones a fetch still writes in.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The clones that a fetch of one backend writes in now. A fetch that took too long goes on in its thread for a while,
/// although nobody waits for it any more.
#[derive(Debug, Clone, Default)]
pub(crate) struct Fetching {
    into: Arc<Mutex<Vec<PathBuf>>>,
}

/// A fetch into a clone, until it is dropped.
#[derive(Debug)]
pub(super) struct Fetch {
    fetching: Fetching,
    path: PathBuf,
}

impl Fetching {
    pub(super) fn begin(&self, path: &Path) -> Fetch {
        self.clones().push(path.to_owned());
        Fetch {
            fetching: self.clone(),
            path: path.to_owned(),
        }
    }

    pub(crate) fn is_into(&self, path: &Path) -> bool {
        self.clones().iter().any(|it| it == path)
    }

    fn clones(&self) -> MutexGuard<'_, Vec<PathBuf>> {
        self.into.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Fetch {
    fn drop(&mut self) {
        let mut into = self.fetching.clones();
        if let Some(this) = into.iter().position(|it| *it == self.path) {
            into.swap_remove(this);
        }
    }
}
