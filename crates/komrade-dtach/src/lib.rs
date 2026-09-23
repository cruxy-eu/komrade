use exn::{Result, ResultExt, bail};
use komrade_pty::{
    AliveError, AttachError, ConnectError, KillError, Pty, PtyBackend, Socket, SpawnError,
};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

/// dtach binary not found on PATH.
#[derive(Error, Debug)]
#[error("dtach not found — install via `brew install dtach` or `apt install dtach`")]
pub struct DtachNotFound;

/// PTY backend using dtach for detached session management.
#[derive(Debug)]
pub struct DtachBackend {
    dtach_path: PathBuf,
}

impl DtachBackend {
    /// Create a new backend, locating the dtach binary on PATH.
    pub fn new() -> Result<Self, DtachNotFound> {
        let dtach_path = which::which("dtach").or_raise(|| DtachNotFound)?;
        Ok(Self { dtach_path })
    }
}

impl PtyBackend for DtachBackend {
    type Pty = DtachPty;

    fn spawn(&self, cmd: &str, socket: &Socket, cwd: &Path) -> Result<DtachPty, SpawnError> {
        if let Some(parent) = socket.path().parent() {
            std::fs::create_dir_all(parent).or_raise(|| SpawnError::Failed(cmd.to_string()))?;
        }

        let status = Command::new(&self.dtach_path)
            .args(["-n", &socket.to_string()])
            .args(["/bin/sh", "-c", cmd])
            .current_dir(cwd)
            .status()
            .or_raise(|| SpawnError::Failed(cmd.to_string()))?;

        if !status.success() {
            bail!(SpawnError::Failed(cmd.to_string()));
        }

        Ok(DtachPty {
            socket: socket.clone(),
            dtach_path: self.dtach_path.clone(),
        })
    }

    fn connect(&self, socket: &Socket) -> Result<DtachPty, ConnectError> {
        if !socket.exists() {
            bail!(ConnectError::NotFound);
        }
        Ok(DtachPty {
            socket: socket.clone(),
            dtach_path: self.dtach_path.clone(),
        })
    }
}

/// Handle to a dtach-managed PTY session.
#[derive(Debug)]
pub struct DtachPty {
    socket: Socket,
    dtach_path: PathBuf,
}

impl Pty for DtachPty {
    fn attach(&self) -> Result<(), AttachError> {
        if !self.socket.exists() {
            bail!(AttachError::NotFound);
        }
        let status = Command::new(&self.dtach_path)
            .args(["-a", &self.socket.to_string()])
            .status()
            .or_raise(|| AttachError::Failed)?;
        if !status.success() {
            bail!(AttachError::Failed);
        }
        Ok(())
    }

    fn attach_cmd(&self, _target: &str) -> String {
        format!("{} -a {}", self.dtach_path.display(), self.socket)
    }

    fn is_alive(&self) -> Result<bool, AliveError> {
        if !self.socket.exists() {
            return Ok(false);
        }
        match UnixStream::connect(self.socket.as_ref()) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    fn kill(&self) -> Result<(), KillError> {
        if !self.socket.exists() {
            return Ok(());
        }
        std::fs::remove_file(self.socket.as_ref()).or_raise(|| KillError::Failed)?;
        Ok(())
    }

    fn socket(&self) -> &Socket {
        &self.socket
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_pty::Socket;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn dtach_backend_is_send_and_sync() {
        assert_send::<DtachBackend>();
        assert_sync::<DtachBackend>();
    }

    #[test]
    fn new_succeeds_when_dtach_available() {
        if std::process::Command::new("dtach")
            .arg("--help")
            .output()
            .is_err()
        {
            return;
        }
        assert!(DtachBackend::new().is_ok());
    }

    #[test]
    fn connect_fails_for_nonexistent_socket() {
        if DtachBackend::new().is_err() {
            return;
        }
        let backend = DtachBackend::new().unwrap();
        let socket = Socket::new("/tmp/nonexistent-komrade-test.sock");
        let result = backend.connect(&socket);
        assert!(result.is_err());
    }
}
