use std::fmt;
use std::path::{Path, PathBuf};

/// Path to a PTY session socket.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Socket(PathBuf);

impl Socket {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn exists(&self) -> bool {
        self.0.exists()
    }
}

impl<T: Into<PathBuf>> From<T> for Socket {
    fn from(path: T) -> Self {
        Self(path.into())
    }
}

impl AsRef<Path> for Socket {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl fmt::Display for Socket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_and_path() {
        let socket = Socket::new("/tmp/test.sock");
        assert_eq!(socket.path(), Path::new("/tmp/test.sock"));
    }

    #[test]
    fn display_shows_path() {
        let socket = Socket::new("/tmp/test.sock");
        assert_eq!(socket.to_string(), "/tmp/test.sock");
    }

    #[test]
    fn as_ref_path() {
        let socket = Socket::new("/tmp/test.sock");
        let path: &Path = socket.as_ref();
        assert_eq!(path, Path::new("/tmp/test.sock"));
    }

    #[test]
    fn equality() {
        let a = Socket::new("/tmp/a.sock");
        let b = Socket::new("/tmp/a.sock");
        let c = Socket::new("/tmp/c.sock");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn serde_round_trip() {
        let socket = Socket::new("/tmp/komrade/abc123.sock");
        let json = serde_json::to_string(&socket).unwrap();
        assert_eq!(json, r#""/tmp/komrade/abc123.sock""#);
        let deserialized: Socket = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, socket);
    }
}
