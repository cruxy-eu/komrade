//! What a terminal is called, and the names that the sessions hand out.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use crate::lobby::Lobby;

/// The name of a terminal on this machine: the tmux session of a session, as `fix-login` or `komrade-lobby`.
///
/// It is what the terminal runtime knows a terminal by, and what `C-b s` lists.
/// It checks nothing: a tmux session that I started by hand may be called anything.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TerminalName(String);

impl TerminalName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name of the terminal of a session in `directory`: the last part of it, made safe as a tmux target.
    /// `.` and `:` mean something there, so they become `_`, as the tmux-sessionizer does.
    pub fn for_directory(directory: &Path) -> Self {
        let name = directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("komrade");
        Self(name.replace(['.', ':'], "_"))
    }

    /// This name, or the first of `<name>-2`, `<name>-3`, … that is not `taken`:
    /// another repository may have a worktree of the same name. The lobby's name is never free.
    pub fn free_among<T>(&self, taken: &BTreeMap<TerminalName, T>) -> Self {
        let is_free = |name: &Self| !taken.contains_key(name) && *name != Lobby::name();
        if is_free(self) {
            return self.clone();
        }
        (2..)
            .map(|suffix| Self(format!("{}-{suffix}", self.0)))
            .find(is_free)
            .expect("a finite set leaves a suffix free")
    }
}

impl From<&str> for TerminalName {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for TerminalName {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl fmt::Display for TerminalName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The name of a terminal client: a window of my terminal emulator that shows a terminal, as `/dev/ttys004`.
///
/// Whoever runs in one knows it, and the terminal runtime finds the client by it. It checks nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientName(String);

impl ClientName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_is_named_after_the_last_part_of_its_directory() {
        assert_eq!(
            TerminalName::for_directory(Path::new("/project/fix-login")),
            TerminalName::new("fix-login")
        );
    }

    #[test]
    fn what_tmux_reads_in_a_target_becomes_an_underscore() {
        assert_eq!(
            TerminalName::for_directory(Path::new("/project/v0.13:fix")),
            TerminalName::new("v0_13_fix")
        );
    }

    #[test]
    fn a_name_that_is_free_is_kept() {
        let name = TerminalName::new("fix-login");

        assert_eq!(name.free_among(&BTreeMap::<_, ()>::new()), name);
    }

    #[test]
    fn the_name_of_the_lobby_is_never_free() {
        assert_eq!(
            Lobby::name().free_among(&BTreeMap::<_, ()>::new()),
            TerminalName::new("komrade-lobby-2")
        );
    }

    #[test]
    fn a_name_that_is_taken_gets_the_first_free_number() {
        let taken = BTreeMap::from([
            (TerminalName::new("fix-login"), ()),
            (TerminalName::new("fix-login-2"), ()),
        ]);

        assert_eq!(
            TerminalName::new("fix-login").free_among(&taken),
            TerminalName::new("fix-login-3")
        );
    }
}
