//! What the CLI knows of the lobby: which tmux session it runs in, and how
//! this binary runs the session picker there.

use komrade_machine::{Caller, Client, DefaultContext, Lobby};
use std::path::Path;

/// Which tmux session this command runs in, and the lobby to go to when it
/// is the one removed: the session picker, as this binary runs it.
pub(crate) fn caller(client: &Client<DefaultContext>) -> Caller {
    let Some(pane) = std::env::var_os("TMUX_PANE") else {
        return Caller::Elsewhere;
    };
    let Some(tmux) = client.pty() else {
        return Caller::Elsewhere;
    };
    let session = match tmux.session_of_pane(&pane.to_string_lossy()) {
        Ok(session) => session,
        Err(error) => {
            tracing::debug!(%error, "could not tell which tmux session this is");
            return Caller::Elsewhere;
        }
    };
    let (Ok(komrade), Some(home)) = (std::env::current_exe(), std::env::home_dir()) else {
        return Caller::Elsewhere;
    };
    Caller::InSession {
        terminal: komrade_machine::terminals::terminal_name(&session),
        lobby: Lobby {
            command: format!("{} session pick", quoted(&komrade)),
            cwd: home,
        },
        now: chrono::Local::now().fixed_offset(),
    }
}

/// `path` as one word of a POSIX shell, which tmux runs a command in.
pub(crate) fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_one_word_of_the_shell_whatever_it_holds() {
        assert_eq!(
            quoted(Path::new("/Users/me/.cargo/bin/komrade")),
            "'/Users/me/.cargo/bin/komrade'"
        );
        assert_eq!(
            quoted(Path::new("/opt/it's here/komrade")),
            r"'/opt/it'\''s here/komrade'"
        );
    }
}
