//! The fleet on a control server of its own, spoken to through its client, as the CLI does.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use komrade_control_api::RunId;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_fleet::{
    FactoryDir, FactoryWorkspaces, FactoryWorkspacesError, FleetDirectory, FleetEvent, FleetStores,
    FoundClone, MemoryDirectoryStore, MemoryFactoryDirs, MemoryFactoryWorkspaces,
    MemoryFleetStores, NamedRepositories,
};
use komrade_fleet_client::{
    ChangeFactory, ChangeFactoryError, DeclareFactory, DeclareFactoryError, Directory, Factory,
    FactoryName, FleetClient, MachineName, RemoveFactory, RemoveFactoryError, Repository,
    RepositoryCode,
};
use komrade_fleet_server::{FleetContext, FleetEvents, FleetServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

fn name(text: &str) -> FactoryName {
    FactoryName::new(text).expect("a factory name")
}

fn laptop() -> MachineName {
    MachineName::new("laptop").expect("a machine name")
}

fn repository(text: &str) -> Repository {
    text.parse().expect("a repository")
}

fn dir(text: &str) -> FactoryDir {
    FactoryDir::new(text).expect("a directory")
}

/// The factory `called` as the wire has it, in the directory of its name below `/git`.
fn code(text: &str) -> RepositoryCode {
    RepositoryCode::new(text).expect("a code")
}

fn factory(called: &str, aliases: &[&str], repositories: &[&str]) -> Factory {
    Factory {
        name: name(called),
        aliases: aliases.iter().copied().map(name).collect(),
        repositories: repositories.iter().copied().map(repository).collect(),
        default_repositories: vec![],
        codes: BTreeMap::new(),
        hub: laptop(),
        directory: Some(format!("/git/{called}").into()),
    }
}

/// The operation that declares `called` in the directory of its name below `/git`, on no named repository.
fn declare(called: &str) -> DeclareFactory {
    DeclareFactory {
        name: name(called),
        aliases: vec![],
        repositories: vec![],
        default_repositories: vec![],
        codes: BTreeMap::new(),
        hub: None,
        directory: Some(format!("/git/{called}").into()),
    }
}

/// Stores in memory that the test looks into while the fleet has them.
struct Shared(Arc<MemoryFleetStores>);

impl FleetStores for Shared {
    type DirectoryStore = MemoryDirectoryStore;

    fn directory(&self) -> &MemoryDirectoryStore {
        self.0.directory()
    }
}

/// The parts of a fleet in memory: its stores, and the clones on its disk. `/git/refused` cannot be made.
struct Parts {
    stores: Shared,
    dirs: MemoryFactoryDirs,
}

impl FleetContext for Parts {
    type Stores = Shared;
    type Dirs = MemoryFactoryDirs;

    fn stores(&self) -> &Shared {
        &self.stores
    }

    fn dirs(&self) -> &MemoryFactoryDirs {
        &self.dirs
    }

    fn workspaces_root(&self) -> FactoryDir {
        dir("/git")
    }

    fn this_machine(&self) -> MachineName {
        laptop()
    }
}

/// The fleet over `stores`, on a control server of its own, on a Unix socket in a directory of the test's own.
struct Served {
    server: ControlServer,
    control: ControlClient,
    client: FleetClient,
    events: FleetEvents,
    _dir: TempDir,
}

impl Served {
    fn start(stores: Arc<MemoryFleetStores>) -> Self {
        Self::with(stores, MemoryFactoryWorkspaces::default())
    }

    fn with(stores: Arc<MemoryFleetStores>, workspaces: impl FactoryWorkspaces + 'static) -> Self {
        let held = TempDir::new().expect("a temporary directory");
        let socket = held.path().join("daemon.sock");
        let parts = Parts {
            stores: Shared(stores),
            dirs: MemoryFactoryDirs::holding([
                clone("/git/komrade/main", "github.com/cruxy-eu/komrade"),
                clone("/git/gmq/main", "github.com/cruxy/gaslightmq"),
            ])
            .refusing(dir("/git/refused")),
        };
        let (fleet, events) = FleetServer::start(parts, workspaces, RunId::from_random_bits(7));
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(fleet).expect("mounted");
        let server = ControlServer::start(plane, UnixListener::bind(&socket).expect("bound"));
        let control =
            ControlClient::new(ControlClientConfiguration::new(socket)).expect("a client");
        Self {
            server,
            client: FleetClient::new(control.clone()),
            control,
            events,
            _dir: held,
        }
    }
}

fn clone(path: &str, of: &str) -> FoundClone {
    FoundClone {
        path: PathBuf::from(path),
        repository: repository(of),
    }
}

/// The directory once it is `expected`, which the end of a search makes it.
async fn once(client: &FleetClient, expected: &[Factory]) -> Directory {
    let mut last = None;
    for _ in 0..200 {
        let directory = client.directory().await.expect("the directory");
        if directory.factories == expected {
            return directory;
        }
        last = Some(directory);
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the factories are not {expected:?}: {last:?}");
}

/// Stores that have kept the directory of `laptop` with the factory `komrade`, at `/git/komrade`.
fn stores_with_komrade() -> Arc<MemoryFleetStores> {
    let komrade = komrade_fleet::Factory::new(
        name("komrade"),
        [name("kp")].into(),
        NamedRepositories::default(),
        laptop(),
    )
    .expect("a factory");
    let mut directory = FleetDirectory::new(laptop());
    directory
        .declare(komrade, Some(dir("/git/komrade")))
        .expect("declared");
    Arc::new(MemoryFleetStores::over(MemoryDirectoryStore::with(
        directory,
    )))
}

#[tokio::test]
async fn the_first_start_keeps_the_directory_of_this_machine_with_no_factory() {
    let stores = Arc::new(MemoryFleetStores::new());
    let served = Served::start(Arc::clone(&stores));

    let directory = served.client.directory().await.expect("the directory");

    assert_eq!(directory.this_machine, laptop());
    assert_eq!(directory.factories, []);
    assert_eq!(
        stores.directory().kept(),
        Some(FleetDirectory::new(laptop()))
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_kept_directory_is_served_and_its_factories_are_searched() {
    let served = Served::start(stores_with_komrade());

    let komrade = factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
    let directory = once(&served.client, &[komrade]).await;

    assert_eq!(directory.this_machine, laptop());
    served.server.stop().await;
}

#[tokio::test]
async fn each_operation_is_answered_kept_and_said() {
    let stores = Arc::new(MemoryFleetStores::new());
    let mut served = Served::start(Arc::clone(&stores));

    let declared = served.client.declare_factory(declare("notes")).await;
    let taken = served
        .client
        .declare_factory(DeclareFactory {
            aliases: vec![name("notes")],
            ..declare("journal")
        })
        .await;
    let elsewhere = served
        .client
        .declare_factory(DeclareFactory {
            hub: Some(MachineName::new("minipc").expect("a machine name")),
            ..declare("journal")
        })
        .await;
    let changed = served
        .client
        .change_factory(ChangeFactory {
            factory: name("notes"),
            aliases: Some(vec![name("n")]),
            repositories: Some(vec![repository("github.com/acme/notes").into()]),
            default_repositories: Some(vec![repository("github.com/acme/notes").into()]),
            codes: BTreeMap::from([(repository("github.com/acme/notes"), Some(code("no")))]),
            directory: None,
        })
        .await;
    let removed = served
        .client
        .remove_factory(RemoveFactory { factory: name("n") })
        .await;

    assert_eq!(declared, Ok(Ok(factory("notes", &[], &[]))));
    assert_eq!(
        taken,
        Ok(Err(DeclareFactoryError::NameTaken {
            name: name("notes"),
            factory: name("notes"),
        }))
    );
    assert_eq!(
        elsewhere,
        Ok(Err(DeclareFactoryError::UnknownHub {
            hub: MachineName::new("minipc").expect("a machine name"),
        }))
    );
    let renamed = Factory {
        default_repositories: vec![repository("github.com/acme/notes")],
        codes: BTreeMap::from([(repository("github.com/acme/notes"), code("no"))]),
        ..factory("notes", &["n"], &["github.com/acme/notes"])
    };
    assert_eq!(changed, Ok(Ok(renamed.clone())));
    assert_eq!(
        removed,
        Ok(Ok(Factory {
            directory: None,
            ..renamed
        }))
    );
    let mut said = Vec::new();
    for _ in 0..6 {
        said.push(served.events.next().await.expect("an event"));
    }
    assert!(matches!(
        said.as_slice(),
        [
            FleetEvent::FactoryDeclared { .. },
            FleetEvent::DirectoryStated { .. },
            FleetEvent::FactoryChanged { .. },
            FleetEvent::DirectoryStated { .. },
            FleetEvent::FactoryRemoved { .. },
            FleetEvent::DirectoryStated { .. },
        ]
    ));
    let kept = stores.directory().kept().expect("the directory is kept");
    assert_eq!(kept.factories().count(), 0);
    served.server.stop().await;
}

#[tokio::test]
async fn a_factory_gets_its_directory_and_the_repositories_of_the_clones_in_it() {
    let served = Served::start(Arc::new(MemoryFleetStores::new()));

    let declared = served
        .client
        .declare_factory(DeclareFactory {
            directory: None,
            ..declare("gmq")
        })
        .await;
    let taken = served
        .client
        .declare_factory(DeclareFactory {
            directory: Some("/git/gmq/".into()),
            ..declare("other")
        })
        .await;
    let relative = served
        .client
        .change_factory(ChangeFactory {
            factory: name("gmq"),
            aliases: None,
            repositories: None,
            default_repositories: None,
            codes: BTreeMap::new(),
            directory: Some("git/gmq".into()),
        })
        .await;
    let refused = served.client.declare_factory(declare("refused")).await;

    let declared = declared.expect("answered").expect("declared");
    assert_eq!(declared.directory, Some("/git/gmq".into()));
    assert_eq!(
        taken,
        Ok(Err(DeclareFactoryError::DirectoryTaken {
            directory: "/git/gmq".into(),
            factory: name("gmq"),
        }))
    );
    assert!(
        matches!(
            relative,
            Ok(Err(ChangeFactoryError::DirectoryUnusable { .. }))
        ),
        "{relative:?}"
    );
    assert!(
        matches!(
            refused,
            Ok(Err(DeclareFactoryError::DirectoryUnusable { .. }))
        ),
        "{refused:?}"
    );
    once(
        &served.client,
        &[factory("gmq", &[], &["github.com/cruxy/gaslightmq"])],
    )
    .await;
    served.server.stop().await;
}

#[tokio::test]
async fn an_operation_that_cannot_be_kept_is_refused_and_changes_nothing() {
    let stores = stores_with_komrade();
    let served = Served::start(Arc::clone(&stores));
    let komrade = factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
    once(&served.client, std::slice::from_ref(&komrade)).await;

    stores.directory().fail();
    let declared = served.client.declare_factory(declare("notes")).await;
    let removed = served
        .client
        .remove_factory(RemoveFactory {
            factory: name("komrade"),
        })
        .await;

    assert!(
        matches!(declared, Ok(Err(DeclareFactoryError::NotKept { .. }))),
        "{declared:?}"
    );
    assert!(
        matches!(removed, Ok(Err(RemoveFactoryError::NotKept { .. }))),
        "{removed:?}"
    );
    let directory = served.client.directory().await.expect("the directory");
    assert_eq!(directory.factories, [komrade]);
    served.server.stop().await;
}

#[tokio::test]
async fn a_store_that_cannot_load_leaves_the_fleet_unavailable_and_makes_no_directory() {
    let stores = Arc::new(MemoryFleetStores::over(MemoryDirectoryStore::unavailable()));
    let served = Served::start(stores);

    let removed = served
        .client
        .remove_factory(RemoveFactory {
            factory: name("komrade"),
        })
        .await;
    let directory = served.client.directory().await;

    assert_eq!(removed, Err(SendError::Unavailable { feature: "fleet" }));
    assert!(directory.is_err(), "{directory:?}");
    served.server.stop().await;
}

#[tokio::test]
async fn a_factory_with_a_workspace_is_not_removed_and_says_which() {
    let inbox: komrade_kernel::WorkspaceAddress = "komrade/fix-inbox".parse().expect("an address");
    let workspaces = MemoryFactoryWorkspaces::default();
    workspaces.state(Ok([inbox.clone()].into()));
    let stores = stores_with_komrade();
    let served = Served::with(Arc::clone(&stores), workspaces);

    let refused = served
        .client
        .remove_factory(RemoveFactory {
            factory: name("kp"),
        })
        .await;

    assert_eq!(
        refused,
        Ok(Err(RemoveFactoryError::HasWorkspaces {
            factory: name("komrade"),
            workspaces: vec![inbox],
        }))
    );
    let kept = stores.directory().kept().expect("the directory is kept");
    assert_eq!(kept.factories().count(), 1);
    served.server.stop().await;
}

/// Workspaces whose feature panics when it is asked.
struct Broken;

impl FactoryWorkspaces for Broken {
    async fn left_in(
        &self,
        _: &FactoryName,
    ) -> Result<std::collections::BTreeSet<komrade_kernel::WorkspaceAddress>, FactoryWorkspacesError>
    {
        panic!("the task of the fleet panics in this test")
    }
}

#[tokio::test]
async fn a_fleet_whose_task_panicked_ends_its_stream_and_answers_that_it_does_not_run() {
    let served = Served::with(stores_with_komrade(), Broken);
    let mut stream = served
        .control
        .follow::<komrade_fleet_client::Fleet>()
        .await
        .expect("followed");
    stream.next().await.expect("the snapshot");
    let remove = || {
        served.client.remove_factory(RemoveFactory {
            factory: name("komrade"),
        })
    };

    let while_it_panics = remove().await;
    let ended = async { while stream.next().await.is_ok() {} };
    tokio::time::timeout(std::time::Duration::from_secs(10), ended)
        .await
        .expect("the stream ends");
    let afterwards = remove().await;

    let unavailable = Err(SendError::Unavailable { feature: "fleet" });
    assert_eq!(while_it_panics, unavailable);
    assert_eq!(afterwards, unavailable);
    assert!(served.client.directory().await.is_err());
    served.server.stop().await;
}
