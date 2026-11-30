//! Git's side of review in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use exn::Exn;
use komrade_review::{
    CheckoutId, CheckoutState, LocalChange, LocalChanges, LocalChangesError, WatchedCheckout,
};

use crate::queue::Queue;

/// Git's side from a list: the state of each checkout that has a worktree.
///
/// A watched checkout is read at once: its state, or [`LocalChangesError::WorktreeGone`] when the list has none.
/// The base that review hands with a checkout changes nothing: the state of a checkout says its own.
///
/// A clone is the same git's side, so a test keeps one while review uses another.
#[derive(Clone)]
pub struct MemoryLocalChanges {
    shared: Arc<Shared>,
}

struct Shared {
    checkouts: Mutex<Checkouts>,
    read: Queue<Result<LocalChange, LocalChangesError>>,
}

#[derive(Default)]
struct Checkouts {
    states: BTreeMap<CheckoutId, CheckoutState>,
    watched: BTreeSet<CheckoutId>,
}

impl MemoryLocalChanges {
    /// Git's side with the worktrees of these checkouts, each in the state it holds.
    pub fn new(states: impl IntoIterator<Item = LocalChange>) -> Self {
        let states = states
            .into_iter()
            .map(|change| (change.checkout, change.state))
            .collect();
        Self {
            shared: Arc::new(Shared {
                checkouts: Mutex::new(Checkouts {
                    states,
                    watched: BTreeSet::new(),
                }),
                read: Queue::new(),
            }),
        }
    }

    /// The worktree of a checkout holds `change.state` from now on. A watched checkout is read at once.
    pub fn set(&self, change: LocalChange) {
        let mut checkouts = self.checkouts();
        checkouts
            .states
            .insert(change.checkout.clone(), change.state.clone());
        if checkouts.watched.contains(&change.checkout) {
            self.shared.read.push(Ok(change));
        }
    }

    /// The worktree of `checkout` is gone. A watched checkout is read at once.
    pub fn remove(&self, checkout: &CheckoutId) {
        let mut checkouts = self.checkouts();
        checkouts.states.remove(checkout);
        if checkouts.watched.contains(checkout) {
            self.shared.read.push(Err(LocalChangesError::WorktreeGone {
                checkout: checkout.clone(),
            }));
        }
    }

    fn checkouts(&self) -> MutexGuard<'_, Checkouts> {
        self.shared
            .checkouts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl LocalChanges for MemoryLocalChanges {
    async fn watch(&self, checkouts: Vec<WatchedCheckout>) {
        let mut held = self.checkouts();
        held.watched = checkouts
            .iter()
            .map(|watched| watched.checkout.clone())
            .collect();
        for WatchedCheckout { checkout, .. } in checkouts {
            let read = match held.states.get(&checkout) {
                Some(state) => Ok(LocalChange {
                    checkout,
                    state: state.clone(),
                }),
                None => Err(LocalChangesError::WorktreeGone { checkout }),
            };
            self.shared.read.push(read);
        }
    }

    async fn next(&self) -> exn::Result<LocalChange, LocalChangesError> {
        self.shared.read.next().await.map_err(Exn::new)
    }
}

#[cfg(test)]
mod tests {
    use komrade_kernel::MachineName;
    use komrade_review::{BranchName, CommitId, DiffState};

    use super::*;

    fn worktree(path: &str) -> CheckoutId {
        CheckoutId {
            machine: MachineName::new("laptop").unwrap(),
            worktree: path.into(),
        }
    }

    fn watched(checkout: &CheckoutId) -> WatchedCheckout {
        WatchedCheckout {
            checkout: checkout.clone(),
            base: None,
        }
    }

    fn one_ahead(head: char) -> CheckoutState {
        CheckoutState {
            base: BranchName::new("main").unwrap(),
            head_commit: CommitId::new(&head.to_string().repeat(40)).unwrap(),
            ahead: 1,
            unpushed: 0,
            uncommitted: false,
            diff: DiffState::new("d1ff").unwrap(),
        }
    }

    #[tokio::test]
    async fn a_watched_checkout_is_read_at_once_and_one_without_a_worktree_is_gone() {
        let one = worktree("/work/one");
        let gone = worktree("/work/gone");
        let git = MemoryLocalChanges::new([LocalChange {
            checkout: one.clone(),
            state: one_ahead('1'),
        }]);

        git.watch(vec![watched(&one), watched(&gone)]).await;

        assert_eq!(
            git.next().await.unwrap(),
            LocalChange {
                checkout: one,
                state: one_ahead('1')
            }
        );
        assert_eq!(
            *git.next().await.unwrap_err(),
            LocalChangesError::WorktreeGone { checkout: gone }
        );
    }

    #[tokio::test]
    async fn a_change_is_read_while_its_checkout_is_watched_and_not_after() {
        let one = worktree("/work/one");
        let two = worktree("/work/two");
        let git = MemoryLocalChanges::new([]);
        git.watch(vec![watched(&one)]).await;
        git.next().await.unwrap_err();

        git.set(LocalChange {
            checkout: two.clone(),
            state: one_ahead('2'),
        });
        git.set(LocalChange {
            checkout: one.clone(),
            state: one_ahead('1'),
        });
        git.remove(&one);

        assert_eq!(git.next().await.unwrap().checkout, one);
        assert_eq!(
            *git.next().await.unwrap_err(),
            LocalChangesError::WorktreeGone { checkout: one }
        );
    }
}
