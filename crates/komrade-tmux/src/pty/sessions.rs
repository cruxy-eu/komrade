use komrade_pty::PtyName;

use crate::client::{Execute, Operations};
use crate::{Context, TmuxError};

use super::{TmuxPtyBackend, exact};

/// A tmux session on the default server, whoever started it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmuxSession {
    pub name: String,
    /// Whether a client shows it.
    pub attached: bool,
    /// In window order.
    pub windows: Vec<TmuxSessionWindow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmuxSessionWindow {
    pub index: u32,
    pub name: String,
    /// Whether it is the session's current window.
    pub active: bool,
}

impl TmuxSession {
    const FORMAT: &str =
        "#{session_name}\t#{session_attached}\t#{window_index}\t#{window_name}\t#{window_active}";

    /// Group `list-windows -a` lines in [`Self::FORMAT`] by session. Lines
    /// that do not parse are left out.
    fn parse(lines: &[String]) -> Vec<Self> {
        let mut sessions: Vec<Self> = Vec::new();
        for line in lines {
            let mut fields = line.split('\t');
            let (Some(name), Some(attached), Some(index), Some(window), Some(active)) = (
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
            ) else {
                continue;
            };
            let Ok(index) = index.parse() else {
                continue;
            };
            let window = TmuxSessionWindow {
                index,
                name: window.to_string(),
                active: active == "1",
            };
            match sessions.iter_mut().find(|session| session.name == name) {
                Some(session) => session.windows.push(window),
                None => sessions.push(Self {
                    name: name.to_string(),
                    attached: attached != "0",
                    windows: vec![window],
                }),
            }
        }
        sessions.sort_by(|a, b| a.name.cmp(&b.name));
        sessions
    }
}

impl<C: Context> TmuxPtyBackend<C> {
    /// Every session on the tmux server, by name, with its windows.
    pub fn sessions(&self) -> Result<Vec<TmuxSession>, TmuxError> {
        let output = self
            .client()
            .list_windows()
            .all()
            .format(TmuxSession::FORMAT)
            .execute()?;
        Ok(TmuxSession::parse(&output.lines))
    }

    /// What the active pane of the session called `name` shows.
    pub fn preview(&self, name: &PtyName) -> Result<String, TmuxError> {
        // A pane target names its session with a trailing colon.
        self.client()
            .capture_pane(&format!("{}:", exact(name)))
            .execute()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_grouped_by_session() {
        let lines = [
            "work\t1\t0\teditor\t0",
            "notes\t0\t0\tzsh\t1",
            "work\t1\t1\tserver\t1",
            "garbage",
        ]
        .map(String::from);

        assert_eq!(
            TmuxSession::parse(&lines),
            vec![
                TmuxSession {
                    name: "notes".to_string(),
                    attached: false,
                    windows: vec![TmuxSessionWindow {
                        index: 0,
                        name: "zsh".to_string(),
                        active: true,
                    }],
                },
                TmuxSession {
                    name: "work".to_string(),
                    attached: true,
                    windows: vec![
                        TmuxSessionWindow {
                            index: 0,
                            name: "editor".to_string(),
                            active: false,
                        },
                        TmuxSessionWindow {
                            index: 1,
                            name: "server".to_string(),
                            active: true,
                        },
                    ],
                },
            ]
        );
    }
}
