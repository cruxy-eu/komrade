//! Where a session lives, and what its terminal is called there.

use komrade_kernel::{KomradeName, SessionName, WorkspaceAddress};

use crate::terminal::TerminalName;

/// Where a session lives. Its place never changes, but from none to a workspace, when its directory is adopted.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    /// In a workspace of a factory: `claude@komrade/fix-inbox`, or `claude@kp/0.19/main` in a folder.
    Workspace { workspace: WorkspaceAddress },
    /// In the home of a Komrade: `yuri`.
    Home { komrade: KomradeName },
    /// In a plain directory, of no workspace and no Komrade: `notes`.
    #[default]
    Free,
}

impl Place {
    /// The name of the terminal of the session `name` here: its address in the order tmux lists well, the factory
    /// first. Each session is a tmux session of its own, as Tom decided on 2026-12-11.
    ///
    /// - In a workspace: `<factory>/<workspace>/<session>`, `komrade/fix-inbox/claude`, with its folders between
    ///   the two: `kp/0_19/main/claude`. A `.` means something in a target of tmux, so it is a `_` here.
    /// - In the home of a Komrade: `<komrade>/<session>`, `yuri/yuri`.
    /// - Free: its name alone, `notes`.
    ///
    /// No name holds a `/` or a `_`, so no two places give one terminal name.
    pub fn terminal_of(&self, name: &SessionName) -> TerminalName {
        match self {
            Place::Workspace { workspace } => {
                TerminalName::new(format!("{workspace}/{name}").replace('.', "_"))
            }
            Place::Home { komrade } => TerminalName::new(format!("{komrade}/{name}")),
            Place::Free => TerminalName::new(name.as_str()),
        }
    }

    /// The name of the session here whose terminal is `terminal`, or `None` for a terminal that no name here gives.
    pub fn name_of(&self, terminal: &TerminalName) -> Option<SessionName> {
        let last = terminal.as_str().rsplit('/').next()?;
        SessionName::new(last)
            .ok()
            .filter(|name| self.terminal_of(name) == *terminal)
    }
}

#[cfg(test)]
mod tests {
    use komrade_kernel::{FactoryName, FolderName, WorkspaceName};

    use super::*;

    fn name(name: &str) -> SessionName {
        SessionName::new(name).unwrap()
    }

    fn workspace(factory: &str, folders: &[&str], name: &str) -> Place {
        Place::Workspace {
            workspace: WorkspaceAddress {
                factory: FactoryName::new(factory).unwrap(),
                folders: folders
                    .iter()
                    .map(|folder| FolderName::new(folder).unwrap())
                    .collect(),
                name: WorkspaceName::new(name).unwrap(),
            },
        }
    }

    #[test]
    fn a_session_of_a_workspace_is_named_by_its_factory_its_workspace_and_its_name() {
        assert_eq!(
            workspace("komrade", &[], "fix-inbox").terminal_of(&name("claude")),
            TerminalName::new("komrade/fix-inbox/claude")
        );
    }

    #[test]
    fn the_folders_of_a_workspace_are_in_the_name_with_no_dot() {
        assert_eq!(
            workspace("kp", &["0.19"], "main").terminal_of(&name("claude")),
            TerminalName::new("kp/0_19/main/claude")
        );
    }

    #[test]
    fn a_home_session_is_named_by_its_komrade_and_its_name() {
        let place = Place::Home {
            komrade: KomradeName::new("yuri").unwrap(),
        };

        assert_eq!(
            place.terminal_of(&name("yuri")),
            TerminalName::new("yuri/yuri")
        );
    }

    #[test]
    fn a_name_is_read_back_from_the_terminal_that_it_gives_and_from_no_other() {
        let main = workspace("kp", &["0.19"], "main");

        assert_eq!(
            main.name_of(&TerminalName::new("kp/0_19/main/claude")),
            Some(name("claude"))
        );
        assert_eq!(main.name_of(&TerminalName::new("main")), None);
        assert_eq!(main.name_of(&TerminalName::new("kp/main/claude")), None);
        assert_eq!(Place::Free.name_of(&TerminalName::new("Notes")), None);
    }

    #[test]
    fn a_free_session_is_named_by_its_name_alone() {
        assert_eq!(
            Place::Free.terminal_of(&name("notes")),
            TerminalName::new("notes")
        );
    }
}
