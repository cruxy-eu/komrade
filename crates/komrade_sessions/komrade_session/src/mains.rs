//! Which session of each workspace is its main one, over the readings of the records.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{SessionId, WorkspaceAddress};

use crate::sessions::{SessionAddresses, SessionsEvent};

/// What was last known of the main sessions, for as long as the daemon runs.
///
/// While the record of a main session cannot be read, it stays the main one: its mail waits, and goes to no other.
#[derive(Debug, Default)]
pub struct KnownMains {
    mains: BTreeMap<WorkspaceAddress, SessionId>,
    /// Those that could not be read at the last reading. `None` before the first one.
    not_read: Option<BTreeSet<SessionId>>,
}

impl KnownMains {
    /// Puts into `addresses`, which were just read, the main sessions that cannot be read now. Says so when others cannot
    /// be read than at the reading before.
    pub fn read(&mut self, addresses: &mut SessionAddresses) -> Option<SessionsEvent> {
        self.put_back(addresses);
        self.mains.clone_from(&addresses.mains);
        let before = self.not_read.replace(addresses.not_read.clone());
        before
            .is_some_and(|before| before != addresses.not_read)
            .then_some(SessionsEvent::RecordsReadable)
    }

    /// Puts into `addresses` the main sessions that cannot be read, and takes nothing over from them.
    pub fn put_back(&self, addresses: &mut SessionAddresses) {
        for (workspace, main) in &self.mains {
            if addresses.not_read.contains(main) {
                addresses.mains.insert(workspace.clone(), main.clone());
            }
        }
    }

    /// I named `main` the main session of `workspace`, also in place of one that cannot be read.
    pub fn named(&mut self, workspace: WorkspaceAddress, main: SessionId) {
        self.mains.insert(workspace, main);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(main: &str, not_read: &[&str]) -> SessionAddresses {
        SessionAddresses {
            mains: [(workspace(), main.into())].into(),
            not_read: not_read.iter().map(|id| (*id).into()).collect(),
            ..SessionAddresses::default()
        }
    }

    fn workspace() -> WorkspaceAddress {
        "komrade/fix-inbox".parse().unwrap()
    }

    #[test]
    fn a_main_session_stays_the_main_one_while_its_record_cannot_be_read() {
        let mut known = KnownMains::default();
        let mut main = |mut addresses: SessionAddresses| {
            let event = known.read(&mut addresses);
            (addresses.mains[&workspace()].to_string(), event.is_some())
        };

        assert_eq!(main(read("a", &[])), ("a".to_owned(), false));
        assert_eq!(main(read("b", &["a"])), ("a".to_owned(), true));
        assert_eq!(main(read("b", &["a"])), ("a".to_owned(), false));
        assert_eq!(main(read("a", &[])), ("a".to_owned(), true));
        assert_eq!(main(read("b", &["a"])), ("a".to_owned(), true));
        assert_eq!(main(read("b", &[])), ("b".to_owned(), true), "it ended");
    }

    #[test]
    fn one_that_i_name_takes_the_place_of_one_that_cannot_be_read() {
        let mut known = KnownMains::default();
        known.read(&mut read("a", &[]));
        known.read(&mut read("b", &["a"]));

        known.named(workspace(), "c".into());

        let mut addresses = read("c", &["a"]);
        known.read(&mut addresses);
        assert_eq!(addresses.mains[&workspace()], "c".into());
    }

    #[test]
    fn what_cannot_be_read_from_the_start_is_no_news() {
        let mut known = KnownMains::default();
        assert_eq!(known.read(&mut read("b", &["a"])), None);
    }
}
