use exn::{Result, ResultExt, bail};
use komrade_pty::{
    AliveError, AttachError, ConnectError, KillError, Pty, PtyBackend, PtyName, SpawnError,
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
///
/// A session called `name` lives at the socket `<socket_dir>/<name>.sock`.
#[derive(Debug)]
pub struct DtachBackend {
    dtach_path: PathBuf,
    socket_dir: PathBuf,
}

impl DtachBackend {
    /// Create a new backend, locating the dtach binary on PATH and keeping
    /// sockets in `socket_dir`.
    pub fn new(socket_dir: impl Into<PathBuf>) -> Result<Self, DtachNotFound> {
        let dtach_path = which::which("dtach").or_raise(|| DtachNotFound)?;
        Ok(Self {
            dtach_path,
            socket_dir: socket_dir.into(),
        })
    }

    fn socket(&self, name: &PtyName) -> PathBuf {
        self.socket_dir.join(format!("{name}.sock"))
    }
}

impl PtyBackend for DtachBackend {
    type Pty = DtachPty;

    fn spawn(&self, cmd: &str, name: &PtyName, cwd: &Path) -> Result<DtachPty, SpawnError> {
        std::fs::create_dir_all(&self.socket_dir)
            .or_raise(|| SpawnError::Failed(cmd.to_string()))?;

        let socket = self.socket(name);
        let status = Command::new(&self.dtach_path)
            .arg("-n")
            .arg(&socket)
            .args(["/bin/sh", "-c", cmd])
            .current_dir(cwd)
            .status()
            .or_raise(|| SpawnError::Failed(cmd.to_string()))?;

        if !status.success() {
            bail!(SpawnError::Failed(cmd.to_string()));
        }

        Ok(DtachPty {
            name: name.clone(),
            socket,
            dtach_path: self.dtach_path.clone(),
        })
    }

    fn connect(&self, name: &PtyName) -> Result<DtachPty, ConnectError> {
        let socket = self.socket(name);
        if !socket.exists() {
            bail!(ConnectError::NotFound);
        }
        Ok(DtachPty {
            name: name.clone(),
            socket,
            dtach_path: self.dtach_path.clone(),
        })
    }
}

/// Handle to a dtach-managed PTY session.
#[derive(Debug)]
pub struct DtachPty {
    name: PtyName,
    socket: PathBuf,
    dtach_path: PathBuf,
}

impl Pty for DtachPty {
    fn attach(&self) -> Result<(), AttachError> {
        if !self.socket.exists() {
            bail!(AttachError::NotFound);
        }
        let status = Command::new(&self.dtach_path)
            .arg("-a")
            .arg(&self.socket)
            .status()
            .or_raise(|| AttachError::Failed)?;
        if !status.success() {
            bail!(AttachError::Failed);
        }
        Ok(())
    }

    fn switch_to(&self) -> Result<(), AttachError> {
        bail!(AttachError::Unsupported)
    }

    fn is_alive(&self) -> Result<bool, AliveError> {
        if !self.socket.exists() {
            return Ok(false);
        }
        match UnixStream::connect(&self.socket) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    fn kill(&self) -> Result<(), KillError> {
        if !self.socket.exists() {
            return Ok(());
        }
        std::fs::remove_file(&self.socket).or_raise(|| KillError::Failed)?;
        Ok(())
    }

    fn name(&self) -> &PtyName {
        &self.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_pty::PtyName;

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
        assert!(DtachBackend::new(std::env::temp_dir().join("komrade-dtach-test")).is_ok());
    }

    #[test]
    fn connect_fails_for_nonexistent_socket() {
        if DtachBackend::new(std::env::temp_dir().join("komrade-dtach-test")).is_err() {
            return;
        }
        let backend = DtachBackend::new(std::env::temp_dir().join("komrade-dtach-test")).unwrap();
        let result = backend.connect(&PtyName::new("nonexistent"));
        assert!(result.is_err());
    }
}
