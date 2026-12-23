//! What the searches of this machine could not read: which of it is new, and so for the log. Sans-IO.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use komrade_workspaces::FoundCheckouts;

/// What the last search of each directory could not read, with why.
#[derive(Debug, Default)]
pub(crate) struct Unread {
    searches: BTreeMap<PathBuf, BTreeMap<PathBuf, String>>,
}

impl Unread {
    /// Takes what a search of `directory` found, and returns what that could not read and the one before it could, or
    /// could not for another reason.
    pub(crate) fn news(
        &mut self,
        directory: &Path,
        found: &FoundCheckouts,
    ) -> BTreeMap<PathBuf, String> {
        let mut unread = found.unreadable.clone();
        unread.extend(found.broken.clone());
        let before = self
            .searches
            .insert(directory.into(), unread.clone())
            .unwrap_or_default();
        unread.retain(|path, reason| before.get(path) != Some(reason));
        unread
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stays_unread_is_news_once_until_it_changes() {
        let mut unread = Unread::default();
        let broken = |reason: &str| FoundCheckouts {
            broken: BTreeMap::from([("/git/kp/old".into(), reason.into())]),
            ..FoundCheckouts::default()
        };
        let mut is_news =
            |found: &FoundCheckouts| !unread.news("/git/kp".as_ref(), found).is_empty();

        assert!(is_news(&broken("its clone is gone")));
        assert!(!is_news(&broken("its clone is gone")));
        assert!(is_news(&broken("permission denied")));
        assert!(!is_news(&FoundCheckouts::default()));
        assert!(
            is_news(&broken("permission denied")),
            "it was well meanwhile"
        );
    }
}
