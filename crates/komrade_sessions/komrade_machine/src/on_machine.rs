//! What this machine says of a session: whether its directory is there, what its PTY session is called, and how its
//! directory is shown here.

use komrade_pty::PtyName;
use komrade_session::Session;

use crate::directory::Directory;
use crate::terminals::pty_name;

/// A session as this machine shows it.
pub trait SessionOnMachine {
    /// What this machine sees of its directory.
    fn directory(&self) -> Directory;

    /// Whether its directory is gone, so that pruning forgets it. One that cannot be reached is not stale.
    fn is_stale(&self) -> bool {
        self.directory() == Directory::Gone
    }

    /// Whether its directory is there to work in: neither gone, nor out of reach.
    fn reaches_directory(&self) -> bool {
        self.directory() == Directory::There
    }

    /// The name of its PTY session.
    fn pty(&self) -> PtyName;

    /// Its directory, shortened for display: `~/g/t/k/main` for `/Users/tom/git/tomverelst/komrade/main`.
    fn short_path(&self) -> String;
}

impl SessionOnMachine for Session {
    fn directory(&self) -> Directory {
        Directory::at(&self.path)
    }

    fn pty(&self) -> PtyName {
        pty_name(&self.terminal())
    }

    fn short_path(&self) -> String {
        let path = self.path.display().to_string();
        let shortened = match dirs::home_dir() {
            Some(home) if path.starts_with(&home.display().to_string()) => {
                path.replacen(&home.display().to_string(), "~", 1)
            }
            _ => path,
        };
        let parts: Vec<&str> = shortened
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        if parts.len() <= 2 {
            return shortened;
        }
        let last = parts.len() - 1;
        let short: Vec<String> = parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                if i == 0 || i == last {
                    part.to_string()
                } else {
                    part.chars().next().unwrap_or('.').to_string()
                }
            })
            .collect();
        if shortened.starts_with('/') {
            format!("/{}", short.join("/"))
        } else {
            short.join("/")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(path: &str) -> Session {
        Session::builder()
            .id("abc123")
            .path(path)
            .branch("fix/api-bug")
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .build()
    }

    #[test]
    fn its_pty_session_is_its_terminal() {
        let session = Session {
            terminal: Some("fix-bug-2".into()),
            ..session("/project/fix-bug")
        };

        assert_eq!(session.pty(), PtyName::new("fix-bug-2"));
    }

    #[test]
    fn a_session_is_stale_when_its_directory_is_gone_and_not_when_that_is_out_of_reach() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("there")).unwrap();
        let at = |path: &str| session(&dir.path().join(path).to_string_lossy());

        let [there, gone, unreachable] = ["there", "gone", "no-disk/gone"].map(at);

        assert!(!there.is_stale() && there.reaches_directory());
        assert!(gone.is_stale() && !gone.reaches_directory());
        assert!(!unreachable.is_stale() && !unreachable.reaches_directory());
    }

    #[test]
    fn a_path_keeps_its_first_and_last_part_and_the_initials_between() {
        assert_eq!(
            session("/home/user/git/project/worktree").short_path(),
            "/home/u/g/p/worktree"
        );
    }
}
