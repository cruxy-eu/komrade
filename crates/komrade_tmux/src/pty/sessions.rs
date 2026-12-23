use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_pty::PtyName;

use crate::client::{Execute, Operations};
use crate::{Context, TmuxError};

use super::{TmuxPty, TmuxPtyBackend, exact};

/// A tmux session on the default server, whoever started it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TmuxSession {
    /// What tmux calls it for as long as it lives, whatever its name is: `$3`.
    pub id: String,
    pub name: String,
    /// Whether a client shows it.
    pub attached: bool,
    /// The directory it was started in.
    pub path: PathBuf,
    /// The directory it was started for, when komrade started it or took
    /// it for that directory's before.
    pub belongs_to: Option<PathBuf>,
    /// When something last happened in it, in seconds.
    pub activity: u64,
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
    /// The session option that says which directory a session belongs to.
    pub(super) const BELONGS_TO: &str = "@komrade_worktree";

    const FORMAT: &str = "#{session_id}\t#{session_name}\t#{session_attached}\t#{session_path}\t#{@komrade_worktree}\t#{session_activity}\t#{window_index}\t#{window_name}\t#{window_active}";

    /// A tmux target for this session, whatever its name holds.
    pub(super) fn target(&self) -> String {
        format!("{}:", self.id)
    }

    /// The session among `sessions` that belongs to the directory `dir`:
    /// the one that says so, or else one that says nothing and was started
    /// in it. Of several, the one last used.
    pub fn of<'a>(sessions: &'a [Self], dir: &Path) -> Option<&'a Self> {
        let dir = Self::resolved(dir);
        let last_used = |belongs: &dyn Fn(&Self) -> bool| {
            sessions
                .iter()
                .filter(|session| belongs(session))
                .max_by_key(|session| session.activity)
        };
        last_used(&|session| session.belongs_to.as_deref() == Some(&dir))
            .or_else(|| last_used(&|session| session.belongs_to.is_none() && session.path == dir))
    }

    /// `dir` without links in it, so one directory is not taken for two.
    fn resolved(dir: &Path) -> PathBuf {
        dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
    }

    /// Group `list-windows -a` lines in [`Self::FORMAT`] by session. Lines
    /// that do not parse are left out.
    fn parse(lines: &[String]) -> Vec<Self> {
        let mut sessions: Vec<Self> = Vec::new();
        for line in lines {
            let mut fields = line.split('\t');
            let (
                Some(id),
                Some(name),
                Some(attached),
                Some(path),
                Some(belongs_to),
                Some(activity),
                Some(index),
                Some(window),
                Some(active),
            ) = (
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
            )
            else {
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
            match sessions.iter_mut().find(|session| session.id == id) {
                Some(session) => session.windows.push(window),
                None => sessions.push(Self {
                    id: id.to_string(),
                    name: name.to_string(),
                    attached: attached != "0",
                    path: Self::resolved(Path::new(path)),
                    belongs_to: (!belongs_to.is_empty())
                        .then(|| Self::resolved(Path::new(belongs_to))),
                    activity: activity.parse().unwrap_or(0),
                    windows: vec![window],
                }),
            }
        }
        sessions.sort_by(|a, b| a.name.cmp(&b.name));
        sessions
    }
}

/// What a question asked in a popup came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupAnswer {
    Yes,
    /// Any other answer, or the popup closed without one.
    No,
    /// No client shows the session, so nobody saw the question.
    NobodyToAsk,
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

    /// The session that the pane `pane` (as `$TMUX_PANE` names it, `%3`)
    /// is in.
    pub fn session_of_pane(&self, pane: &str) -> Result<PtyName, TmuxError> {
        let name = self
            .client()
            .display_message("#{session_name}")
            .target(pane)
            .execute()?;
        Ok(PtyName::new(name))
    }

    /// Run `command` in a popup over a client that shows the session called
    /// `session`, and wait for its answer: yes when it exits with success.
    pub fn ask_in_popup(
        &self,
        session: &PtyName,
        title: &str,
        command: &str,
    ) -> Result<PopupAnswer, TmuxError> {
        let clients = self
            .client()
            .list_clients()
            .format("#{client_name}")
            .target_session(&exact(session))
            .execute()?;
        let Some(client) = clients.first() else {
            return Ok(PopupAnswer::NobodyToAsk);
        };
        let yes = self
            .client()
            .display_popup(command)
            .client(client)
            .title(title)
            .size(76, 12)
            .execute()?;
        Ok(if yes {
            PopupAnswer::Yes
        } else {
            PopupAnswer::No
        })
    }

    /// What the active pane of the session called `name` shows.
    pub fn preview(&self, name: &PtyName) -> Result<String, TmuxError> {
        TmuxPty::called(name.clone(), Arc::clone(&self.ctx)).capture()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::MockBackend;

    #[test]
    fn a_popup_asks_on_the_first_client_of_the_session() {
        let ctx = Arc::new(MockContext::new(
            MockBackend::new().with_responses(vec!["/dev/ttys004\n/dev/ttys009\n", ""]),
        ));
        let backend = TmuxPtyBackend::new(Arc::clone(&ctx));

        let answer = backend
            .ask_in_popup(&PtyName::new("gmq/fix-foo"), " KOMRADE ", "ask")
            .unwrap();

        assert_eq!(answer, PopupAnswer::Yes);
        let calls = ctx.backend().all_args();
        assert_eq!(
            calls[0],
            vec![
                "list-clients",
                "-F",
                "#{client_name}",
                "-t",
                "=gmq/fix-foo:"
            ]
        );
        assert_eq!(
            &calls[1][..4],
            ["display-popup", "-E", "-c", "/dev/ttys004"]
        );
    }

    #[test]
    fn a_session_nobody_shows_cannot_be_asked() {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout("")));
        let backend = TmuxPtyBackend::new(Arc::clone(&ctx));

        let answer = backend
            .ask_in_popup(&PtyName::new("gmq/fix-foo"), " KOMRADE ", "ask")
            .unwrap();

        assert_eq!(answer, PopupAnswer::NobodyToAsk);
        assert_eq!(ctx.backend().all_args().len(), 1);
    }

    #[test]
    fn windows_are_grouped_by_session() {
        let lines = [
            "$1\twork\t1\t/git/work\t/git/work\t20\t0\teditor\t0",
            "$2\tnotes\t0\t/git/notes\t\t10\t0\tzsh\t1",
            "$1\twork\t1\t/git/work\t/git/work\t20\t1\tserver\t1",
            "garbage",
        ]
        .map(String::from);

        assert_eq!(
            TmuxSession::parse(&lines),
            vec![
                TmuxSession {
                    id: "$2".to_string(),
                    name: "notes".to_string(),
                    attached: false,
                    path: PathBuf::from("/git/notes"),
                    belongs_to: None,
                    activity: 10,
                    windows: vec![TmuxSessionWindow {
                        index: 0,
                        name: "zsh".to_string(),
                        active: true,
                    }],
                },
                TmuxSession {
                    id: "$1".to_string(),
                    name: "work".to_string(),
                    attached: true,
                    path: PathBuf::from("/git/work"),
                    belongs_to: Some(PathBuf::from("/git/work")),
                    activity: 20,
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

    fn session(name: &str, path: &str, belongs_to: Option<&str>, activity: u64) -> TmuxSession {
        TmuxSession {
            name: name.to_string(),
            path: PathBuf::from(path),
            belongs_to: belongs_to.map(PathBuf::from),
            activity,
            ..TmuxSession::default()
        }
    }

    fn name_of(sessions: &[TmuxSession], dir: &str) -> Option<String> {
        TmuxSession::of(sessions, Path::new(dir)).map(|session| session.name.clone())
    }

    #[test]
    fn a_session_belongs_to_the_directory_it_says_whatever_it_is_called() {
        let sessions = [
            session("main", "/git/komrade/main", Some("/git/komrade/main"), 1),
            session("main-2", "/git/herdr/main", Some("/git/herdr/main"), 2),
        ];

        assert_eq!(
            name_of(&sessions, "/git/komrade/main").as_deref(),
            Some("main")
        );
        assert_eq!(
            name_of(&sessions, "/git/herdr/main").as_deref(),
            Some("main-2")
        );
        assert_eq!(name_of(&sessions, "/git/kp/main"), None);
    }

    #[test]
    fn a_session_that_says_nothing_belongs_to_where_it_was_started() {
        let sessions = [
            session("old", "/git/komrade/main", None, 1),
            session("newer", "/git/komrade/main", None, 2),
        ];

        assert_eq!(
            name_of(&sessions, "/git/komrade/main").as_deref(),
            Some("newer")
        );
    }

    #[test]
    fn a_session_that_says_where_it_belongs_goes_before_one_started_there() {
        let sessions = [
            session("by-hand", "/git/komrade/main", None, 9),
            session("komrade", "/elsewhere", Some("/git/komrade/main"), 1),
        ];

        assert_eq!(
            name_of(&sessions, "/git/komrade/main").as_deref(),
            Some("komrade")
        );
    }

    #[test]
    fn a_session_started_in_a_directory_for_another_is_not_that_directory_s() {
        let sessions = [session(
            "moved",
            "/git/komrade/main",
            Some("/git/herdr/main"),
            1,
        )];

        assert_eq!(name_of(&sessions, "/git/komrade/main"), None);
        assert_eq!(
            name_of(&sessions, "/git/herdr/main").as_deref(),
            Some("moved")
        );
    }
}
