//! A typed client of the fleet on the control plane: one method for each operation, and the directory as it is now.
//!
//! It re-exports the types of `komrade_fleet_api` that its methods name, so its callers depend on it alone.
//!
//! ```no_run
//! use komrade_control_client::{ControlClient, ControlClientConfiguration};
//! use komrade_fleet_client::{FleetClient, RemoveFactory};
//!
//! # async fn remove(factory: komrade_fleet_client::FactoryName) {
//! let configuration = ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock");
//! let control = ControlClient::new(configuration).expect("a client");
//! let fleet = FleetClient::new(control);
//! match fleet.remove_factory(RemoveFactory { factory }).await {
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

use komrade_control_api::StreamMessage;
use komrade_control_client::{ControlClient, SendError, StreamError};

pub use komrade_fleet_api::{
    ChangeFactory, ChangeFactoryError, DeclareFactory, DeclareFactoryError, Directory,
    DirectoryChange, Factory, Fleet, Machine, RemoveFactory, RemoveFactoryError,
};
pub use komrade_fleet_api::{
    FactoryName, MachineName, NamedRepository, Repository, RepositoryCode,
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

    /// The fleet directory as it is now: the snapshot of the live state, after which the stream is closed.
    ///
    /// # Errors
    ///
    /// [`StreamError`] when the live state could not be followed, or did not start with a snapshot.
    pub async fn directory(&self) -> Result<Directory, StreamError> {
        let mut stream = self
            .control
            .follow::<Fleet>()
            .await
            .map_err(|error| (*error).clone())?;
        let first = stream.next().await.map_err(|error| (*error).clone());
        stream.close().await;
        match first? {
            StreamMessage::Snapshot(snapshot) => Ok(snapshot.state),
            _ => Err(StreamError::Unreadable),
        }
    }

    /// Declares a factory, with the daemon's machine as its hub.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn declare_factory(
        &self,
        declare: DeclareFactory,
    ) -> Result<Result<Factory, DeclareFactoryError>, SendError> {
        self.control
            .send(declare)
            .await
            .map_err(|error| (*error).clone())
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
        self.control
            .send(change)
            .await
            .map_err(|error| (*error).clone())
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
        self.control
            .send(remove)
            .await
            .map_err(|error| (*error).clone())
    }
}
