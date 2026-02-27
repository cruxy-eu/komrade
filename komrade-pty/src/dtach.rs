use crate::{Pty, PtyBackend, PtyError};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;

/// PTY backend using dtach for detached session management.
#[derive(Debug)]
pub struct DtachBackend {
    dtach_path: PathBuf,
}

impl DtachBackend {
    /// Create a new backend, locating the dtach binary on PATH.
    pub fn new() -> Result<Self, PtyError> {
        let dtach_path = which::which("dtach").map_err(|_| PtyError::DtachNotFound)?;
        Ok(Self { dtach_path })
    }
}

impl PtyBackend for DtachBackend {
    type Pty = DtachPty;

    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<DtachPty, PtyError> {
        if let Some(parent) = socket.parent() {
            std::fs::create_dir_all(parent).map_err(|source| PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source,
            })?;
        }

        let status = Command::new(&self.dtach_path)
            .args(["-n", &socket.display().to_string()])
            .args(["/bin/sh", "-c", cmd])
            .current_dir(cwd)
            .status()
            .map_err(|source| PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source,
            })?;

        if !status.success() {
            return Err(PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source: std::io::Error::other(
                    format!("dtach exited with status {status}"),
                ),
            });
        }

        Ok(DtachPty {
            socket: socket.to_path_buf(),
            dtach_path: self.dtach_path.clone(),
        })
    }

    fn connect(&self, socket: &Path) -> Result<DtachPty, PtyError> {
        if !socket.exists() {
            return Err(PtyError::SocketNotFound {
                socket: socket.to_path_buf(),
            });
        }
        Ok(DtachPty {
            socket: socket.to_path_buf(),
            dtach_path: self.dtach_path.clone(),
        })
    }
}

/// Handle to a dtach-managed PTY session.
#[derive(Debug)]
pub struct DtachPty {
    socket: PathBuf,
    dtach_path: PathBuf,
}

impl Pty for DtachPty {
    fn attach(&self) -> Result<(), PtyError> {
        if !self.socket.exists() {
            return Err(PtyError::SocketNotFound {
                socket: self.socket.clone(),
            });
        }
        let status = Command::new(&self.dtach_path)
            .args(["-a", &self.socket.display().to_string()])
            .status()
            .map_err(|source| PtyError::AttachFailed {
                socket: self.socket.clone(),
                source,
            })?;
        if !status.success() {
            return Err(PtyError::AttachFailed {
                socket: self.socket.clone(),
                source: std::io::Error::other(
                    format!("dtach exited with status {status}"),
                ),
            });
        }
        Ok(())
    }

    fn attach_cmd(&self) -> String {
        format!("{} -a {}", self.dtach_path.display(), self.socket.display())
    }

    fn is_alive(&self) -> Result<bool, PtyError> {
        if !self.socket.exists() {
            return Ok(false);
        }
        match UnixStream::connect(&self.socket) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    fn kill(&self) -> Result<(), PtyError> {
        if !self.socket.exists() {
            return Ok(());
        }
        std::fs::remove_file(&self.socket).map_err(|source| PtyError::KillFailed { source })?;
        Ok(())
    }

    fn socket(&self) -> &Path {
        &self.socket
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let result = backend.connect(Path::new("/tmp/nonexistent-komrade-test.sock"));
        assert!(result.is_err());
    }
}
