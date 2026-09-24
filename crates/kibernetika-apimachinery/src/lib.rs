//! Kubernetes-like apimachinery: what a resource is.
//!
//! Every [`Resource`] carries [`ObjectMeta`], whatever its kind.
//! Deletion is a request: it sets [`ObjectMeta::deletion_timestamp`], and the
//! resource stays until every [`Finalizer`] is removed by whoever put it
//! there, after cleaning up.

use std::fmt;

use chrono::{DateTime, Utc};

/// Anything that carries [`ObjectMeta`].
pub trait Resource {
    fn metadata(&self) -> &ObjectMeta;
    fn metadata_mut(&mut self) -> &mut ObjectMeta;
}

/// Bookkeeping a resource carries, as opposed to the thing it describes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectMeta {
    /// When deletion was requested; set once, never cleared.
    pub deletion_timestamp: Option<DateTime<Utc>>,
    /// Who must clean up before the resource may be removed.
    pub finalizers: Vec<Finalizer>,
}

impl ObjectMeta {
    /// Request deletion `at`; a repeated request keeps the first time.
    pub fn delete(&mut self, at: DateTime<Utc>) {
        self.deletion_timestamp.get_or_insert(at);
    }

    pub fn is_deleted(&self) -> bool {
        self.deletion_timestamp.is_some()
    }

    pub fn add_finalizer(&mut self, finalizer: Finalizer) {
        if !self.has_finalizer(&finalizer) {
            self.finalizers.push(finalizer);
        }
    }

    pub fn remove_finalizer(&mut self, finalizer: &Finalizer) {
        self.finalizers.retain(|f| f != finalizer);
    }

    pub fn has_finalizer(&self, finalizer: &Finalizer) -> bool {
        self.finalizers.contains(finalizer)
    }

    /// Deleted, and nobody is left to clean up: the resource can go.
    pub fn is_removable(&self) -> bool {
        self.is_deleted() && self.finalizers.is_empty()
    }
}

/// A key naming who cleans up after a resource (e.g. `komrade.io/session`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Finalizer(String);

impl Finalizer {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Finalizer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn at(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).unwrap()
    }

    #[test]
    fn a_repeated_delete_keeps_the_first_time() {
        let mut meta = ObjectMeta::default();
        meta.delete(at(1));
        meta.delete(at(2));
        assert_eq!(meta.deletion_timestamp, Some(at(1)));
    }

    #[test]
    fn finalizers_are_added_once_and_removed() {
        let session = Finalizer::new("komrade.io/session");
        let mut meta = ObjectMeta::default();
        meta.add_finalizer(session.clone());
        meta.add_finalizer(session.clone());
        assert_eq!(meta.finalizers, std::slice::from_ref(&session));
        meta.remove_finalizer(&session);
        assert!(!meta.has_finalizer(&session));
    }

    #[test]
    fn removable_once_deleted_without_finalizers() {
        let session = Finalizer::new("komrade.io/session");
        let mut meta = ObjectMeta::default();
        assert!(!meta.is_removable());

        meta.add_finalizer(session.clone());
        meta.delete(at(1));
        assert!(!meta.is_removable());

        meta.remove_finalizer(&session);
        assert!(meta.is_removable());
    }
}
