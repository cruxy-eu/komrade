use std::fmt;

/// Name of a PTY session.
///
/// Opaque to callers: each backend maps it onto its own handle (a tmux session
/// name, a dtach socket path, …).
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct PtyName(String);

impl PtyName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for PtyName {
    fn from(name: &str) -> Self {
        Self(name.to_string())
    }
}

impl From<String> for PtyName {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl fmt::Display for PtyName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_shows_name() {
        assert_eq!(PtyName::new("fix-login").to_string(), "fix-login");
    }

    #[test]
    fn equality() {
        assert_eq!(PtyName::new("a"), PtyName::from("a"));
        assert_ne!(PtyName::new("a"), PtyName::new("b"));
    }

    #[test]
    fn serde_round_trip() {
        let name = PtyName::new("fix-login");
        let json = serde_json::to_string(&name).unwrap();
        assert_eq!(json, r#""fix-login""#);
        let back: PtyName = serde_json::from_str(&json).unwrap();
        assert_eq!(back, name);
    }
}
