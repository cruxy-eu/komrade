//! What every [`WorkspaceStore`] does, with the [`LayoutStore`] next to it, as one check: the stores in memory and the
//! archive on SQLite both pass it.
//!
//! ```ignore
//! komrade_workspaces_conformance::check::<MyStoreUnderTest>().await;
//! ```
//!
//! Beside it is how a test comes to a workspace, for the tests of every crate: [`a_workspace`] and [`changed`].

use std::path::Path;

use chrono::DateTime;
use komrade_kernel::{Address, MachineName, ProjectName, WorkspaceAddress};
use komrade_workspaces::{
    Direction, FirstSession, ForgottenClone, IfWorkIsLost, KeptWorkspaces, Layout, LayoutStore,
    Pane, PaneId, PaneLayout, PaneLayoutParts, PaneTree, Placement, Share, Split, SplitId, Tab,
    Unfinished, Workspace, WorkspaceDir, WorkspaceRepository, WorkspaceStore, WorkspaceTitle,
};

mod workspace;

pub use workspace::{a_workspace, changed};

/// The stores to check, over one place, made empty for each part of the check.
pub trait StoreUnderTest {
    type Store: WorkspaceStore;
    type Layouts: LayoutStore;

    /// A new store that has kept nothing, with whatever it needs to live.
    fn new() -> impl Future<Output = Self>;

    fn store(&self) -> &Self::Store;

    fn layouts(&self) -> &Self::Layouts;
}

/// Runs every part of the check, each on a store of its own, and panics at the first that fails.
pub async fn check<T: StoreUnderTest>() {
    an_empty_store_holds_nothing::<T>().await;
    each_workspace_is_loaded_whole_with_its_project::<T>().await;
    saving_again_replaces_a_workspace::<T>().await;
    a_repository_that_joins_is_kept::<T>().await;
    a_removed_workspace_leaves_its_address::<T>().await;
    a_forgotten_workspace_leaves_its_directory_too::<T>().await;
    a_withdrawn_workspace_leaves_nothing::<T>().await;
    a_layout_is_loaded_whole_and_replaces_the_one_before::<T>().await;
    a_layout_goes_with_its_workspace_and_with_nothing_else::<T>().await;
    a_layout_of_no_workspace_is_not_kept::<T>().await;
}

fn kp() -> ProjectName {
    ProjectName::new("kp").expect("a project name")
}

fn address(text: &str) -> WorkspaceAddress {
    match text.parse().expect("an address") {
        Address::Workspace { workspace } => workspace,
        other => panic!("no workspace: {other}"),
    }
}

/// The workspace at `at`, in `directory`, on two repositories, the first with a stack.
fn workspace(at: &str, directory: &str) -> Workspace {
    let touches = |repository: &str, branches: &[&str]| WorkspaceRepository {
        repository: repository.parse().expect("a repository"),
        branches: branches
            .iter()
            .map(|branch| branch.parse().expect("a branch"))
            .collect(),
        base: branches
            .first()
            .map(|_| "feat/users".parse().expect("a branch")),
    };
    a_workspace(at, |it| {
        it.directory = WorkspaceDir::new(Path::new(directory)).expect("a directory");
        it.layout = Layout::HoldsWorktrees;
        it.title = WorkspaceTitle::new("authz").expect("a title");
        it.prompt = Some("authz\nfor the platform".into());
        it.parent = Some(address("kp/0.19/users"));
        it.first_session = Some(FirstSession::Shell);
        it.repositories = vec![
            touches("github.com/acme/platform", &["feat/authz", "feat/authz-ui"]),
            touches("gitlab.com/acme/tools/docs", &[]),
        ];
        it.placed_at = DateTime::from_timestamp(1_800_000_000, 0);
        it.unfinished = Some(Unfinished::Making);
    })
}

fn kept(workspaces: Vec<Workspace>, retired: &[&str]) -> KeptWorkspaces {
    KeptWorkspaces {
        workspaces,
        retired: retired.iter().copied().map(address).collect(),
        ..KeptWorkspaces::default()
    }
}

async fn load<S: WorkspaceStore>(store: &S) -> KeptWorkspaces {
    let mut loaded = store.load(&kp()).await.expect("loaded");
    loaded
        .workspaces
        .sort_by(|one, other| one.parts().address.cmp(&other.parts().address));
    loaded
}

async fn an_empty_store_holds_nothing<T: StoreUnderTest>() {
    let under_test = T::new().await;

    assert_eq!(
        load(under_test.store()).await,
        KeptWorkspaces::default(),
        "an empty store holds nothing"
    );
}

async fn each_workspace_is_loaded_whole_with_its_project<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let (authz, main) = (
        workspace("kp/0.19/authz", "0.19/feat_authz"),
        workspace("kp/main", ""),
    );

    for workspace in [&main, &authz, &workspace("kp-docs/main", "main")] {
        store.save(workspace).await.expect("saved");
    }

    assert_eq!(
        load(store).await,
        kept(vec![main, authz], &[]),
        "the workspaces of one project are loaded whole, and no other's"
    );
}

async fn saving_again_replaces_a_workspace<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let at = |seconds| DateTime::from_timestamp(seconds, 0).expect("a moment");
    let later = changed(workspace("kp/main", "main"), |it| {
        it.metadata.delete(at(2_000_000_000));
        it.layout = Layout::IsWorktree;
        it.title = WorkspaceTitle::new("the main one").expect("a title");
        it.prompt = None;
        it.placement = Placement::Machine {
            machine: MachineName::new("laptop").expect("a machine name"),
        };
        it.parent = None;
        it.first_session = None;
        it.repositories = vec![];
        it.archived_at = Some(at(1_900_000_000));
        it.unfinished = Some(Unfinished::Ending {
            if_work_is_lost: IfWorkIsLost::Refuse,
        });
    });

    store
        .save(&workspace("kp/main", "main"))
        .await
        .expect("saved");
    store.save(&later).await.expect("saved again");

    assert_eq!(
        load(store).await,
        kept(vec![later], &[]),
        "the later workspace replaces the one before"
    );
}

async fn a_repository_that_joins_is_kept<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let joined_by_the_docs = changed(workspace("kp/main", "main"), |it| {
        it.unfinished = Some(Unfinished::Adding {
            repository: "gitlab.com/acme/tools/docs".parse().expect("a repository"),
        });
    });

    store.save(&joined_by_the_docs).await.expect("saved");

    assert_eq!(
        load(store).await,
        kept(vec![joined_by_the_docs], &[]),
        "which repository joins is kept"
    );
}

async fn a_removed_workspace_leaves_its_address<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let main = workspace("kp/main", "main");

    store.save(&main).await.expect("saved");
    store
        .save(&workspace("kp/0.19/main", "0.19/main"))
        .await
        .expect("saved");
    store
        .remove(&address("kp/0.19/main"))
        .await
        .expect("removed");

    assert_eq!(
        load(store).await,
        kept(vec![main], &["kp/0.19/main"]),
        "a workspace that was removed is gone, and its address stays used"
    );
}

async fn a_withdrawn_workspace_leaves_nothing<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let main = workspace("kp/main", "main");
    let other = workspace("kp/other", "other");

    store.save(&main).await.expect("saved");
    store.save(&other).await.expect("saved");
    store
        .withdraw(&other.parts().address)
        .await
        .expect("withdrawn");

    assert_eq!(
        load(store).await,
        kept(vec![main], &[]),
        "a workspace that was withdrawn is gone, and its address is free again"
    );
}

async fn a_forgotten_workspace_leaves_its_directory_too<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let main = workspace("kp/main", "main");
    let clone = ForgottenClone {
        directory: "/git/kp/main".into(),
        placed_at: main.parts().placed_at,
    };
    let of_before = ForgottenClone {
        placed_at: None,
        ..clone.clone()
    };

    store.save(&main).await.expect("saved");
    store
        .forget(&main.parts().address, &clone)
        .await
        .expect("forgotten");
    let forgotten = load(store).await;
    store
        .forget(&main.parts().address, &of_before)
        .await
        .expect("forgotten again");
    let not_said = load(store).await;
    store.save(&main).await.expect("saved again");
    let again = load(store).await;
    store.remove(&main.parts().address).await.expect("removed");

    assert_eq!(
        forgotten,
        KeptWorkspaces {
            forgotten: [(main.parts().address.clone(), clone)].into(),
            ..kept(vec![], &["kp/main"])
        },
        "a workspace that was forgotten leaves its address, and the clone that may be it again"
    );
    assert_eq!(
        not_said.forgotten,
        [(main.parts().address.clone(), of_before)].into(),
        "when it was placed is not made up"
    );
    assert_eq!(again, kept(vec![main], &[]), "it is a workspace again");
    assert_eq!(
        load(store).await,
        kept(vec![], &["kp/main"]),
        "once it was removed, no directory may have its address again"
    );
}

/// The workspace at `at`, laid out in two panes, the upper one with a session and the changes.
fn layout(at: &str) -> PaneLayout {
    let session = |id: &str| Tab::Session { id: id.into() };
    let parts = PaneLayoutParts {
        workspace: address(at),
        root: PaneTree::Split(Box::new(Split {
            id: SplitId(3),
            direction: Direction::Down,
            share: Share::new(300_000).expect("a share"),
            first: PaneTree::Pane(Pane {
                id: PaneId(1),
                tabs: vec![session("a1b2c3d4"), Tab::Changes],
            }),
            second: PaneTree::Pane(Pane {
                id: PaneId(2),
                tabs: vec![session("e5f6a7b8")],
            }),
        })),
        closed: ["c9d0e1f2".into()].into(),
        next: 9,
    };
    PaneLayout::from_parts(parts).expect("a layout")
}

async fn layouts<S: LayoutStore>(store: &S) -> Vec<PaneLayout> {
    let mut loaded = store.load().await.expect("loaded");
    loaded.sort_by(|one, other| one.workspace().cmp(other.workspace()));
    loaded
}

async fn a_layout_is_loaded_whole_and_replaces_the_one_before<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let (store, kept) = (under_test.store(), under_test.layouts());
    let (main, docs) = (layout("kp/main"), layout("kp-docs/main"));
    for at in ["kp/main", "kp-docs/main"] {
        store.save(&workspace(at, "main")).await.expect("saved");
    }

    let before = layouts(kept).await;
    kept.save(&PaneLayout::new(address("kp/main")))
        .await
        .expect("saved");
    kept.save(&main).await.expect("saved again");
    kept.save(&docs).await.expect("saved");

    let mut expected = vec![main, docs];
    expected.sort_by(|one, other| one.workspace().cmp(other.workspace()));
    assert_eq!(before, [], "an empty store holds no layout");
    assert_eq!(
        layouts(kept).await,
        expected,
        "the layouts of every project are loaded whole, each as it was last saved"
    );
}

async fn a_layout_goes_with_its_workspace_and_with_nothing_else<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let (store, kept) = (under_test.store(), under_test.layouts());
    let archived = changed(workspace("kp/archived", "archived"), |it| {
        it.archived_at = Some(DateTime::from_timestamp(1_900_000_000, 0).expect("a moment"));
        it.repositories = vec![];
    });
    for name in ["archived", "forgotten", "removed", "withdrawn"] {
        let at = format!("kp/{name}");
        store.save(&workspace(&at, name)).await.expect("saved");
        kept.save(&layout(&at)).await.expect("saved");
    }

    store.save(&archived).await.expect("archived");
    let clone = ForgottenClone {
        directory: "/git/kp/forgotten".into(),
        placed_at: None,
    };
    let forgotten = address("kp/forgotten");
    store.forget(&forgotten, &clone).await.expect("gone");
    store.remove(&address("kp/removed")).await.expect("gone");
    store
        .withdraw(&address("kp/withdrawn"))
        .await
        .expect("gone");

    assert_eq!(
        layouts(kept).await,
        [layout("kp/archived")],
        "the layout of a workspace that is still kept stays, and no other"
    );
}

async fn a_layout_of_no_workspace_is_not_kept<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let (store, kept) = (under_test.store(), under_test.layouts());
    let main = workspace("kp/main", "main");

    store.save(&main).await.expect("saved");
    store.remove(&main.parts().address).await.expect("removed");
    for at in ["kp/main", "kp/never"] {
        kept.save(&layout(at)).await.expect("nothing to do");
    }

    assert_eq!(
        layouts(kept).await,
        [],
        "a layout that is saved late does not come back without its workspace"
    );
}

#[cfg(test)]
mod tests {
    use komrade_workspaces::MemoryWorkspaceStore;

    use super::*;

    struct InMemory(MemoryWorkspaceStore);

    impl StoreUnderTest for InMemory {
        type Store = MemoryWorkspaceStore;
        type Layouts = MemoryWorkspaceStore;

        async fn new() -> Self {
            Self(MemoryWorkspaceStore::new())
        }

        fn store(&self) -> &MemoryWorkspaceStore {
            &self.0
        }

        fn layouts(&self) -> &MemoryWorkspaceStore {
            &self.0
        }
    }

    #[tokio::test]
    async fn the_store_in_memory_passes() {
        check::<InMemory>().await;
    }
}
