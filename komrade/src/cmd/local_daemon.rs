//! The daemon on this machine, as the commands that need it reach it.

use std::path::{Path, PathBuf};

use komrade_api_client::{ApiClient, RequestError};
use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;

use crate::cmd::CmdError;

/// The socket of the daemon that a command speaks to: `socket`, or the default one.
pub fn daemon_socket(socket: Option<PathBuf>) -> Result<PathBuf, CmdError> {
    socket
        .or_else(|| {
            KomradeDirs::from_env()
                .ok()
                .map(|dirs| dirs.socket("daemon"))
        })
        .ok_or_raise(|| CmdError::failed("No location for the daemon socket; pass --socket"))
}

/// That no daemon listens on `socket`, in words.
pub fn no_daemon(socket: &Path) -> CmdError {
    CmdError::failed(format!(
        "No komrade daemon running (nothing listening on {}). Start one with `komrade daemon`.",
        socket.display()
    ))
}

pub struct LocalDaemon {
    pub client: ApiClient,
    socket: PathBuf,
}

impl LocalDaemon {
    /// The daemon listening on `socket`, or on the default socket.
    pub fn at(socket: Option<PathBuf>) -> Result<Self, CmdError> {
        let socket = daemon_socket(socket)?;
        let client = ApiClient::unix(&socket)
            .or_raise(|| CmdError::failed("Failed to create API client"))?;
        Ok(Self { client, socket })
    }

    /// What the daemon answered. That no daemon is running is said as
    /// such; anything else that went wrong is `failed`.
    pub fn answer<T, E>(
        &self,
        answer: std::result::Result<T, RequestError<E>>,
        failed: &str,
    ) -> Result<T, CmdError>
    where
        E: std::error::Error + Send + Sync + 'static,
    {
        match answer {
            Ok(answer) => Ok(answer),
            Err(RequestError::Transport(e)) if e.is_connect() => {
                bail!(no_daemon(&self.socket))
            }
            Err(e) => Err(e).or_raise(|| CmdError::failed(failed)),
        }
    }
}
