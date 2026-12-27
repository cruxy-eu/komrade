//! A typed client of the fleet on the control plane: one method for each operation, and the directory, as it is now or
//! as it changes.
//!
//! It re-exports the types of `komrade_fleet_api` that its methods name, so its callers depend on it alone.
//!
//! ```no_run
//! use komrade_control_client::{ControlClient, ControlClientConfiguration};
//! use komrade_fleet_client::{FleetClient, RemoveProject};
//!
//! # async fn remove(project: komrade_fleet_client::ProjectName) {
//! let configuration = ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock");
//! let control = ControlClient::new(configuration).expect("a client");
//! let fleet = FleetClient::new(control);
//! match fleet.remove_project(RemoveProject { project }).await {
//!     Ok(Ok(removed)) => println!("removed {}", removed.name),
//!     Ok(Err(refused)) => println!("{refused}"),
//!     Err(unsent) => println!("{unsent}"),
//! }
//! # }
//! ```
//!
//! # IO
//!
//! It does none of its own: it calls `komrade_control_client`.

use komrade_control_api::Operation;
use komrade_control_client::{
    ControlClient, LiveStream, SendError, StreamError, SubjectStream, SubjectStreamError,
};

pub use komrade_fleet_api::{
    Activity, AddMachine, AddMachineError, ChangeFactory, ChangeFactoryError, ChangePolling,
    ChangePollingError, ChangeProject, ChangeProjectError, Daemon, DeclareFactory,
    DeclareFactoryError, DeclareProject, DeclareProjectError, Directory, DirectoryChange, Factory,
    Fleet, Health, Invitation, ListMachines, ListMachinesError, ListedMachine, Machine, Mesh,
    OffMesh, PairMachine, PairMachineError, PairedMachine, PairingTicket, PollingChange, Project,
    Reach, RemoveFactory, RemoveFactoryError, RemoveMachine, RemoveMachineError, RemoveProject,
    RemoveProjectError, ThisDaemon,
};
pub use komrade_fleet_api::{
    FactoryName, MachineName, NamedRepository, ProjectName, Repository, RepositoryCode,
};

/// A client of the fleet, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct FleetClient {
    control: ControlClient,
}

impl FleetClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Follows the fleet directory: the whole of it first, then what changes in it.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow`] says.
    pub async fn follow(&self) -> Result<LiveStream<Fleet>, StreamError> {
        let stream = self.control.follow().await;
        stream.map_err(|error| (*error).clone())
    }

    /// The fleet directory as it is now.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::snapshot`] says.
    pub async fn directory(&self) -> Result<Directory, StreamError> {
        let directory = self.control.snapshot::<Fleet>().await;
        directory.map_err(|error| (*error).clone())
    }

    /// Declares a factory.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn declare_factory(
        &self,
        declare: DeclareFactory,
    ) -> Result<Result<Factory, DeclareFactoryError>, SendError> {
        self.send(declare).await
    }

    /// Changes a factory.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn change_factory(
        &self,
        change: ChangeFactory,
    ) -> Result<Result<Factory, ChangeFactoryError>, SendError> {
        self.send(change).await
    }

    /// Removes a factory.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn remove_factory(
        &self,
        remove: RemoveFactory,
    ) -> Result<Result<Factory, RemoveFactoryError>, SendError> {
        self.send(remove).await
    }

    /// Declares a project.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn declare_project(
        &self,
        declare: DeclareProject,
    ) -> Result<Result<Project, DeclareProjectError>, SendError> {
        self.send(declare).await
    }

    /// Changes a project.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn change_project(
        &self,
        change: ChangeProject,
    ) -> Result<Result<Project, ChangeProjectError>, SendError> {
        self.send(change).await
    }

    /// Removes a project.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn remove_project(
        &self,
        remove: RemoveProject,
    ) -> Result<Result<Project, RemoveProjectError>, SendError> {
        self.send(remove).await
    }

    /// Has the daemon hand out a ticket, which another machine is added with.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn pair_machine(&self) -> Result<Result<Invitation, PairMachineError>, SendError> {
        self.send(PairMachine {}).await
    }

    /// Adds the machine that handed out a ticket, which waits for that machine.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn add_machine(
        &self,
        add: AddMachine,
    ) -> Result<Result<PairedMachine, AddMachineError>, SendError> {
        self.send(add).await
    }

    /// Every machine that the daemon's one is paired with, each asked now whether it is there.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn list_machines(
        &self,
    ) -> Result<Result<Vec<ListedMachine>, ListMachinesError>, SendError> {
        self.send(ListMachines {}).await
    }

    /// Removes a machine.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn remove_machine(
        &self,
        remove: RemoveMachine,
    ) -> Result<Result<PairedMachine, RemoveMachineError>, SendError> {
        self.send(remove).await
    }

    /// Changes one thing of what the daemon polls, and returns its health after that.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn change_polling(
        &self,
        change: PollingChange,
    ) -> Result<Result<Health, ChangePollingError>, SendError> {
        self.send(ChangePolling { change }).await
    }

    /// Opens the stream of the health of the daemon, which does not count as activity.
    ///
    /// # Errors
    ///
    /// [`SubjectStreamError`] when the stream did not open, as [`ControlClient::follow_subject`] says.
    pub async fn follow_health(&self) -> Result<SubjectStream<Daemon>, SubjectStreamError> {
        self.control
            .follow_subject::<Daemon>(&ThisDaemon {})
            .await
            .map_err(|error| (*error).clone())
    }

    async fn send<O: Operation>(
        &self,
        operation: O,
    ) -> Result<Result<O::Answer, O::Error>, SendError> {
        self.control
            .send(operation)
            .await
            .map_err(|error| (*error).clone())
    }
}
