//! The fleet on a control server of its own, spoken to through its client, as the CLI does.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use komrade_control_api::{RunId, StreamMessage};
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_fleet::{
    Factory as DeclaredFactory, FleetDirectory, FleetEvent, FleetStores, FoundClone,
    MemoryDaemonHealth, MemoryDirectoryStore, MemoryFleetStores, MemoryPairing, MemoryPollingStore,
    MemoryProjectDirs, MemoryProjectWorkspaces, MeshState, NamedRepositories, PairedMachine,
    ProjectDir, ProjectWorkspaces, ProjectWorkspacesError,
};
use komrade_fleet_client::{
    Activity, AddMachine, AddMachineError, ChangeFactory, ChangeProject, ChangeProjectError,
    DeclareFactory, DeclareFactoryError, DeclareProject, DeclareProjectError, Directory,
    DirectoryChange, Factory, FactoryName, Fleet, FleetClient, Health, ListMachinesError,
    MachineName, Mesh, OffMesh, PairMachineError, PairingTicket, PollingChange, Project,
    ProjectName, Reach, RemoveFactory, RemoveFactoryError, RemoveMachine, RemoveMachineError,
    RemoveProject, RemoveProjectError, Repository, RepositoryCode,
};
use komrade_fleet_server::{FleetContext, FleetEvents, FleetServer};
use komrade_kernel::KomradeName;
use tempfile::TempDir;
use tokio::net::UnixListener;

fn name(text: &str) -> ProjectName {
    ProjectName::new(text).expect("a project name")
}

fn laptop() -> MachineName {
    MachineName::new("laptop").expect("a machine name")
}

fn repository(text: &str) -> Repository {
    text.parse().expect("a repository")
}

fn dir(text: &str) -> ProjectDir {
    ProjectDir::new(text).expect("a directory")
}

fn code(text: &str) -> RepositoryCode {
    RepositoryCode::new(text).expect("a code")
}

fn tom() -> KomradeName {
    KomradeName::new("tom").expect("a name")
}

fn acme() -> FactoryName {
    FactoryName::new("acme").expect("a factory name")
}

/// The directory of `laptop` with the factory `acme`, and no project.
fn directory_with_acme() -> FleetDirectory {
    let mut directory = FleetDirectory::new(laptop(), tom());
    directory
        .declare_factory(DeclaredFactory::new(acme(), [].into(), laptop()).expect("a factory"))
        .expect("declared");
    directory
}

/// Stores that have kept the directory of `laptop` with the factory `acme`, and no project.
fn stores_with_acme() -> Arc<MemoryFleetStores> {
    Arc::new(MemoryFleetStores::over(MemoryDirectoryStore::with(
        directory_with_acme(),
    )))
}

/// The project `called` of `acme` as the wire has it, in the directory of its name below `/git`.
fn project(called: &str, aliases: &[&str], repositories: &[&str]) -> Project {
    Project {
        name: name(called),
        factory: acme(),
        aliases: aliases.iter().copied().map(name).collect(),
        repositories: repositories.iter().copied().map(repository).collect(),
        default_repositories: vec![],
        codes: BTreeMap::new(),
        directory: Some(format!("/git/{called}").into()),
    }
}

/// The operation that declares `called` in the directory of its name below `/git`, on no named repository.
fn declare(called: &str) -> DeclareProject {
    DeclareProject {
        name: name(called),
        factory: None,
        aliases: vec![],
        repositories: vec![],
        default_repositories: vec![],
        codes: BTreeMap::new(),
        directory: Some(format!("/git/{called}").into()),
    }
}

/// Stores in memory that the test looks into while the fleet has them.
struct Shared(Arc<MemoryFleetStores>);

impl FleetStores for Shared {
    type DirectoryStore = MemoryDirectoryStore;
    type PollingStore = MemoryPollingStore;

    fn directory(&self) -> &MemoryDirectoryStore {
        self.0.directory()
    }

    fn polling(&self) -> &MemoryPollingStore {
        self.0.polling()
    }
}

/// The parts of a fleet in memory: its stores, and its disk. `/git/refused` cannot be made.
struct Parts {
    stores: Shared,
    dirs: MemoryProjectDirs,
    pairing: MemoryPairing,
    health: MemoryDaemonHealth,
}

impl FleetContext for Parts {
    type Stores = Shared;
    type Dirs = MemoryProjectDirs;

    fn stores(&self) -> &Shared {
        &self.stores
    }

    fn dirs(&self) -> &MemoryProjectDirs {
        &self.dirs
    }

    type Pairing = MemoryPairing;

    fn pairing(&self) -> &MemoryPairing {
        &self.pairing
    }

    type Health = MemoryDaemonHealth;

    fn health(&self) -> &MemoryDaemonHealth {
        &self.health
    }

    fn workspaces_root(&self) -> ProjectDir {
        dir("/git")
    }

    fn this_machine(&self) -> MachineName {
        laptop()
    }

    fn me(&self) -> KomradeName {
        tom()
    }
}

/// The fleet over `stores`, on a control server of its own, on a Unix socket in a directory of the test's own.
struct Served {
    server: ControlServer,
    control: ControlClient,
    client: FleetClient,
    events: FleetEvents,
    pairing: MemoryPairing,
    fleet: FleetServer,
    _dir: TempDir,
}

impl Served {
    fn start(stores: Arc<MemoryFleetStores>) -> Self {
        Self::with(stores, MemoryProjectWorkspaces::default())
    }

    fn with(stores: Arc<MemoryFleetStores>, workspaces: impl ProjectWorkspaces + 'static) -> Self {
        let held = TempDir::new().expect("a temporary directory");
        let socket = held.path().join("daemon.sock");
        let parts = Parts {
            stores: Shared(stores),
            dirs: MemoryProjectDirs::refusing(dir("/git/refused")),
            pairing: MemoryPairing::default(),
            health: MemoryDaemonHealth::default(),
        };
        let pairing = parts.pairing.clone();
        let (fleet, events) = FleetServer::start(parts, workspaces, RunId::from_random_bits(7));
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(fleet.clone()).expect("mounted");
        plane.mount_subject(fleet.health()).expect("mounted");
        let server = ControlServer::start(plane, UnixListener::bind(&socket).expect("bound"));
        let control =
            ControlClient::new(ControlClientConfiguration::new(socket)).expect("a client");
        Self {
            server,
            client: FleetClient::new(control.clone()),
            control,
            events,
            pairing,
            fleet,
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

/// What `wait` gives, which a test does not wait for without an end.
async fn soon<T>(wait: impl Future<Output = T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(60), wait)
        .await
        .expect("it comes in time")
}

/// The directory once it is `expected`, which the end of a search makes it.
async fn once(client: &FleetClient, expected: &[Project]) -> Directory {
    let mut last = None;
    for _ in 0..200 {
        let directory = client.directory().await.expect("the directory");
        if directory.projects == expected {
            return directory;
        }
        last = Some(directory);
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the projects are not {expected:?}: {last:?}");
}

/// Stores that have kept the directory of `laptop` with the project `komrade`, at `/git/komrade`.
fn stores_with_komrade() -> Arc<MemoryFleetStores> {
    let komrade = komrade_fleet::Project::new(
        name("komrade"),
        [name("kp")].into(),
        NamedRepositories::default(),
        acme(),
    )
    .expect("a project");
    let mut directory = directory_with_acme();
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
    assert_eq!(directory.me, tom());
    assert_eq!(directory.factories, []);
    assert_eq!(directory.projects, []);
    assert_eq!(
        stores.directory().kept(),
        Some(FleetDirectory::new(laptop(), tom()))
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_kept_directory_is_served_with_the_clones_that_are_stated() {
    let served = Served::start(stores_with_komrade());
    let main = clone("/git/komrade/main", "github.com/cruxy-eu/komrade");
    let clones = BTreeMap::from([(name("komrade"), BTreeSet::from([main]))]);
    served.fleet.clones_stated(clones);

    let komrade = project("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
    let directory = once(&served.client, &[komrade]).await;

    assert_eq!(directory.this_machine, laptop());
    served.server.stop().await;
}

#[tokio::test]
async fn a_factory_is_declared_changed_and_removed_once_it_has_no_project() {
    let stores = Arc::new(MemoryFleetStores::new());
    let served = Served::start(Arc::clone(&stores));
    let client = &served.client;
    let ac = FactoryName::new("ac").expect("a factory name");
    let declaring = |hub: Option<&str>| DeclareFactory {
        name: acme(),
        aliases: vec![],
        hub: hub.map(|hub| MachineName::new(hub).expect("a machine name")),
    };

    let homeless = client.declare_project(declare("notes")).await;
    let elsewhere = client.declare_factory(declaring(Some("minipc"))).await;
    let declared = client.declare_factory(declaring(None)).await;
    let changed = client
        .change_factory(ChangeFactory {
            factory: acme(),
            aliases: Some(vec![ac.clone()]),
        })
        .await;
    let notes = client.declare_project(declare("notes")).await;
    let directory = client.directory().await.expect("the directory");
    let refused = client
        .remove_factory(RemoveFactory {
            factory: ac.clone(),
        })
        .await;
    client
        .remove_project(RemoveProject {
            project: name("notes"),
        })
        .await
        .expect("answered")
        .expect("removed");
    let removed = client
        .remove_factory(RemoveFactory {
            factory: ac.clone(),
        })
        .await;

    let factory = |aliases: Vec<FactoryName>| Factory {
        name: acme(),
        aliases,
        hub: laptop(),
    };
    assert_eq!(homeless, Ok(Err(DeclareProjectError::NoFactory)));
    assert_eq!(
        elsewhere,
        Ok(Err(DeclareFactoryError::UnknownHub {
            hub: MachineName::new("minipc").expect("a machine name"),
        }))
    );
    assert_eq!(declared, Ok(Ok(factory(vec![]))));
    assert_eq!(changed, Ok(Ok(factory(vec![ac.clone()]))));
    assert_eq!(notes, Ok(Ok(project("notes", &[], &[]))));
    assert_eq!(directory.factories, [factory(vec![ac.clone()])]);
    assert_eq!(
        refused,
        Ok(Err(RemoveFactoryError::HasProjects {
            factory: acme(),
            projects: vec![name("notes")],
        }))
    );
    assert_eq!(removed, Ok(Ok(factory(vec![ac]))));
    let kept = stores.directory().kept().expect("the directory is kept");
    assert_eq!(kept, FleetDirectory::new(laptop(), tom()));
    served.server.stop().await;
}

#[tokio::test]
async fn each_operation_is_answered_kept_and_said() {
    let stores = stores_with_acme();
    let mut served = Served::start(Arc::clone(&stores));

    let declared = served.client.declare_project(declare("notes")).await;
    let taken = served
        .client
        .declare_project(DeclareProject {
            aliases: vec![name("notes")],
            ..declare("journal")
        })
        .await;
    let elsewhere = served
        .client
        .declare_project(DeclareProject {
            factory: Some(FactoryName::new("home").expect("a factory name")),
            ..declare("journal")
        })
        .await;
    let changed = served
        .client
        .change_project(ChangeProject {
            project: name("notes"),
            factory: None,
            aliases: Some(vec![name("n")]),
            repositories: Some(vec![repository("github.com/acme/notes").into()]),
            default_repositories: Some(vec![repository("github.com/acme/notes").into()]),
            codes: BTreeMap::from([(repository("github.com/acme/notes"), Some(code("no")))]),
            directory: None,
        })
        .await;
    let removed = served
        .client
        .remove_project(RemoveProject { project: name("n") })
        .await;

    assert_eq!(declared, Ok(Ok(project("notes", &[], &[]))));
    assert_eq!(
        taken,
        Ok(Err(DeclareProjectError::NameTaken {
            name: name("notes"),
            project: name("notes"),
        }))
    );
    assert_eq!(
        elsewhere,
        Ok(Err(DeclareProjectError::UnknownFactory {
            name: FactoryName::new("home").expect("a factory name"),
        }))
    );
    let renamed = Project {
        default_repositories: vec![repository("github.com/acme/notes")],
        codes: BTreeMap::from([(repository("github.com/acme/notes"), code("no"))]),
        ..project("notes", &["n"], &["github.com/acme/notes"])
    };
    assert_eq!(changed, Ok(Ok(renamed.clone())));
    assert_eq!(
        removed,
        Ok(Ok(Project {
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
            FleetEvent::ProjectDeclared { .. },
            FleetEvent::DirectoryStated { .. },
            FleetEvent::ProjectChanged { .. },
            FleetEvent::DirectoryStated { .. },
            FleetEvent::ProjectRemoved { .. },
            FleetEvent::DirectoryStated { .. },
        ]
    ));
    let kept = stores.directory().kept().expect("the directory is kept");
    assert_eq!(kept.projects().count(), 0);
    served.server.stop().await;
}

#[tokio::test]
async fn a_project_gets_its_directory_and_the_repositories_of_the_clones_in_it() {
    let served = Served::start(stores_with_acme());

    let declared = served
        .client
        .declare_project(DeclareProject {
            directory: None,
            ..declare("gmq")
        })
        .await;
    let taken = served
        .client
        .declare_project(DeclareProject {
            directory: Some("/git/gmq/".into()),
            ..declare("other")
        })
        .await;
    let relative = served
        .client
        .change_project(ChangeProject {
            project: name("gmq"),
            factory: None,
            aliases: None,
            repositories: None,
            default_repositories: None,
            codes: BTreeMap::new(),
            directory: Some("git/gmq".into()),
        })
        .await;
    let refused = served.client.declare_project(declare("refused")).await;

    let declared = declared.expect("answered").expect("declared");
    assert_eq!(declared.directory, Some("/git/gmq".into()));
    assert_eq!(
        taken,
        Ok(Err(DeclareProjectError::DirectoryTaken {
            directory: "/git/gmq".into(),
            project: name("gmq"),
        }))
    );
    assert!(
        matches!(
            relative,
            Ok(Err(ChangeProjectError::DirectoryUnusable { .. }))
        ),
        "{relative:?}"
    );
    assert!(
        matches!(
            refused,
            Ok(Err(DeclareProjectError::DirectoryUnusable { .. }))
        ),
        "{refused:?}"
    );
    let main = clone("/git/gmq/main", "github.com/cruxy/gaslightmq");
    let clones = BTreeMap::from([(name("gmq"), BTreeSet::from([main]))]);
    served.fleet.clones_stated(clones);
    once(
        &served.client,
        &[project("gmq", &[], &["github.com/cruxy/gaslightmq"])],
    )
    .await;
    served.server.stop().await;
}

#[tokio::test]
async fn an_operation_that_cannot_be_kept_is_refused_and_changes_nothing() {
    let stores = stores_with_komrade();
    let served = Served::start(Arc::clone(&stores));
    let komrade = project("komrade", &["kp"], &[]);
    once(&served.client, std::slice::from_ref(&komrade)).await;

    stores.directory().fail();
    let declared = served.client.declare_project(declare("notes")).await;
    let removed = served
        .client
        .remove_project(RemoveProject {
            project: name("komrade"),
        })
        .await;

    assert!(
        matches!(declared, Ok(Err(DeclareProjectError::NotKept { .. }))),
        "{declared:?}"
    );
    assert!(
        matches!(removed, Ok(Err(RemoveProjectError::NotKept { .. }))),
        "{removed:?}"
    );
    let directory = served.client.directory().await.expect("the directory");
    assert_eq!(directory.projects, [komrade]);
    served.server.stop().await;
}

#[tokio::test]
async fn a_store_that_cannot_load_leaves_the_fleet_unavailable_and_makes_no_directory() {
    let stores = Arc::new(MemoryFleetStores::over(MemoryDirectoryStore::unavailable()));
    let served = Served::start(stores);

    let removed = served
        .client
        .remove_project(RemoveProject {
            project: name("komrade"),
        })
        .await;
    let directory = served.client.directory().await;

    assert_eq!(removed, Err(SendError::Unavailable { feature: "fleet" }));
    assert!(directory.is_err(), "{directory:?}");
    served.server.stop().await;
}

#[tokio::test]
async fn a_project_with_a_workspace_is_not_removed_and_says_which() {
    let inbox: komrade_kernel::WorkspaceAddress = "komrade/fix-inbox".parse().expect("an address");
    let workspaces = MemoryProjectWorkspaces::default();
    workspaces.state(Ok([inbox.clone()].into()));
    let stores = stores_with_komrade();
    let served = Served::with(Arc::clone(&stores), workspaces);

    let refused = served
        .client
        .remove_project(RemoveProject {
            project: name("kp"),
        })
        .await;

    assert_eq!(
        refused,
        Ok(Err(RemoveProjectError::HasWorkspaces {
            project: name("komrade"),
            workspaces: vec![inbox],
        }))
    );
    let kept = stores.directory().kept().expect("the directory is kept");
    assert_eq!(kept.projects().count(), 1);
    served.server.stop().await;
}

/// Workspaces whose feature panics when it is asked.
struct Broken;

impl ProjectWorkspaces for Broken {
    async fn left_in(
        &self,
        _: &ProjectName,
    ) -> Result<std::collections::BTreeSet<komrade_kernel::WorkspaceAddress>, ProjectWorkspacesError>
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
        served.client.remove_project(RemoveProject {
            project: name("komrade"),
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

fn devbox() -> MachineName {
    MachineName::new("devbox").expect("a machine name")
}

/// The operation that adds the machine `9a` as `devbox`.
fn add_devbox() -> AddMachine {
    AddMachine {
        name: devbox(),
        ticket: PairingTicket::new(MemoryPairing::ticket_of("9a").as_str()),
    }
}

/// A machine that is on the mesh, and knows `machines`.
fn joined(machines: Vec<PairedMachine>) -> MeshState {
    MeshState::Joined {
        id: "3f".into(),
        machines,
    }
}

#[tokio::test]
async fn a_machine_that_is_added_is_reached_and_not_let_in_until_it_is_removed() {
    let served = Served::start(Arc::new(MemoryFleetStores::new()));
    served.pairing.tell(joined(vec![]));

    let added = served.client.add_machine(add_devbox()).await;
    let listed = served.client.list_machines().await;
    let removed = served
        .client
        .remove_machine(RemoveMachine { name: devbox() })
        .await;
    let again = served
        .client
        .remove_machine(RemoveMachine { name: devbox() })
        .await;

    let added = added.expect("answered").expect("added");
    assert!(added.outbound && !added.inbound);
    let listed = listed.expect("answered").expect("listed");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].machine, added);
    assert_eq!(listed[0].reach, Reach::Answers);
    assert_eq!(removed, Ok(Ok(added)));
    assert_eq!(
        again,
        Ok(Err(RemoveMachineError::UnknownMachine { name: devbox() }))
    );
}

#[tokio::test]
async fn a_daemon_that_is_not_on_the_mesh_says_why_in_its_state_and_to_each_operation() {
    let served = Served::start(Arc::new(MemoryFleetStores::new()));
    let error = OffMesh::Local;

    let directory = served.client.directory().await.expect("the directory");

    assert_eq!(directory.mesh, Mesh::Local);
    assert_eq!(
        served.client.pair_machine().await,
        Ok(Err(PairMachineError::OffMesh {
            error: error.clone()
        }))
    );
    assert_eq!(
        served.client.add_machine(add_devbox()).await,
        Ok(Err(AddMachineError::OffMesh {
            error: error.clone()
        }))
    );
    assert_eq!(
        served.client.list_machines().await,
        Ok(Err(ListMachinesError::OffMesh {
            error: error.clone()
        }))
    );
    assert_eq!(
        served
            .client
            .remove_machine(RemoveMachine { name: devbox() })
            .await,
        Ok(Err(RemoveMachineError::OffMesh { error }))
    );
}

#[tokio::test]
async fn a_follower_of_the_fleet_hears_that_the_daemon_joined_and_who_was_paired() {
    let served = Served::start(Arc::new(MemoryFleetStores::new()));
    let mut stream = served.control.follow::<Fleet>().await.expect("followed");
    let snapshot = soon(stream.next()).await.expect("a snapshot");
    assert!(matches!(snapshot, StreamMessage::Snapshot(_)));

    served.pairing.tell(joined(vec![]));
    let joined = soon(stream.next()).await.expect("a change");
    let added = served
        .client
        .add_machine(add_devbox())
        .await
        .expect("answered")
        .expect("added");
    let paired = soon(stream.next()).await.expect("a change");

    let mesh_of = |message| match message {
        StreamMessage::Change(change) => match change.change {
            DirectoryChange::MeshChanged { mesh } => mesh,
            other => panic!("no change of the mesh: {other:?}"),
        },
        other => panic!("no change: {other:?}"),
    };
    let on_the_mesh = |machines| Mesh::Joined {
        id: "3f".into(),
        machines,
    };
    assert_eq!(mesh_of(joined), on_the_mesh(vec![]));
    assert_eq!(mesh_of(paired), on_the_mesh(vec![added]));
}

#[tokio::test]
async fn a_follower_of_the_health_hears_each_change_of_the_polling_also_without_a_directory() {
    let stores = MemoryFleetStores::over(MemoryDirectoryStore::unavailable());
    let served = Served::start(Arc::new(stores));
    let mut stream = served.client.follow_health().await.expect("followed");
    let StreamMessage::Snapshot(snapshot) = soon(stream.next()).await.expect("a snapshot") else {
        panic!("the stream starts with a snapshot");
    };

    let stopped = served.client.change_polling(PollingChange::Stop).await;
    assert!(stopped.is_ok(), "{stopped:?}");
    let StreamMessage::Change(change) = soon(stream.next()).await.expect("a change") else {
        panic!("a change follows");
    };

    let health = |activity| Health {
        activity,
        github_polling: true,
    };
    assert_eq!(snapshot.state, health(Activity::Active));
    assert_eq!(stopped, Ok(Ok(health(Activity::Idle))));
    assert_eq!(change.change, health(Activity::Idle));
}

#[tokio::test]
async fn no_ticket_is_in_the_live_state_neither_one_handed_out_nor_one_that_paired() {
    let served = Served::start(Arc::new(MemoryFleetStores::new()));
    served.pairing.tell(joined(vec![]));

    let handed_out = served.client.pair_machine().await;
    let handed_out = handed_out.expect("answered").expect("a ticket").ticket;
    let add = add_devbox();
    let added = served.client.add_machine(add.clone()).await;
    added.expect("answered").expect("added");

    let mut stream = served.control.follow::<Fleet>().await.expect("followed");
    let snapshot = soon(stream.next()).await.expect("a snapshot");
    let state = serde_json::to_string(&snapshot).expect("written");
    for ticket in [handed_out, add.ticket] {
        assert!(!state.contains(ticket.as_str()), "{state}");
    }
}

#[tokio::test]
async fn a_machine_is_paired_also_without_a_directory() {
    let stores = MemoryFleetStores::over(MemoryDirectoryStore::unavailable());
    let served = Served::start(Arc::new(stores));
    served.pairing.tell(joined(vec![]));
    assert!(served.client.directory().await.is_err());

    let added = served.client.add_machine(add_devbox()).await;

    let added = added.expect("answered").expect("added");
    assert_eq!(added.name, devbox());
}
