use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_pty::{PtyName, StartedBy};

use crate::client::{Execute, Operations};
use crate::{Context, TmuxError};

use super::{TmuxPty, TmuxPtyBackend, clients, exact};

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
    pub started_by: StartedBy,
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

    /// The session option that says that komrade started a session. Unlike [`Self::BELONGS_TO`], one that was started
    /// by hand never gets it.
    pub(super) const STARTED: &str = "@komrade_started";

    const FORMAT: &str = "#{session_id}\t#{session_name}\t#{session_attached}\t#{session_path}\t#{@komrade_worktree}\t#{session_activity}\t#{window_index}\t#{window_name}\t#{window_active}\t#{@komrade_started}";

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
            let started_by = match fields.next() {
                None | Some("") => StartedBy::NotKnown,
                Some(_) => StartedBy::Komrade,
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
                    started_by,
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
    No,
    /// No client shows the session, so nobody saw the question.
    NobodyToAsk,
    /// The command in the popup gave no answer: the popup never opened, as over a client that shows another one, or it was
    /// closed.
    NotAnswered,
}

impl PopupAnswer {
    /// What the command in a popup exits with for a yes. tmux exits with 0 when it opened no popup, and neither tmux nor
    /// a shell exits with this one or [`NO`](Self::NO) by itself.
    pub const YES: u8 = 87;
    /// What it exits with for a no.
    pub const NO: u8 = 88;

    fn from_exit(code: Option<i32>) -> Self {
        match code.and_then(|code| u8::try_from(code).ok()) {
            Some(Self::YES) => Self::Yes,
            Some(Self::NO) => Self::No,
            _ => Self::NotAnswered,
        }
    }
}

impl<C: Context> TmuxPtyBackend<C> {
    /// How wide the popup of [`ask_in_popup`](Self::ask_in_popup) is.
    pub const POPUP_WIDTH: u16 = 76;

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

    /// The client that a command run from here acts on, as `switch-client` takes it: the one that shows the pane it runs
    /// in, or the one that was used last. It is never one that draws a [`TmuxStream`](super::TmuxStream), whoever has
    /// that open. `None` when no other client is attached.
    pub fn current_client(&self) -> Result<Option<String>, TmuxError> {
        clients::of_the_user(&self.client())
    }

    /// Show `line` on the border above the pane `pane`, as `$TMUX_PANE` names it, in place of what it showed, or no
    /// border when there is none.
    pub fn show_above(&self, pane: &str, line: Option<&str>) -> Result<(), TmuxError> {
        let set = |option: &str, value: &str| {
            self.client()
                .set_option(option)
                .window()
                .target(pane)
                .value(value)
                .execute()
        };
        let Some(line) = line else {
            return set("pane-border-status", "off");
        };
        // tmux reads styles after a `#`, and the time after a `%`.
        let escaped = line.replace('#', "##").replace('%', "%%");
        set("pane-border-format", &format!(" {escaped} "))?;
        set("pane-border-status", "top")
    }

    /// Run `command` in a popup of `height` lines over the client that was used last of those that show the session called
    /// `session`, and wait for its answer: it exits with [`PopupAnswer::YES`] or
    /// [`PopupAnswer::NO`].
    pub fn ask_in_popup(
        &self,
        session: &PtyName,
        title: &str,
        command: &str,
        height: u16,
    ) -> Result<PopupAnswer, TmuxError> {
        // One that draws a stream counts too: whoever is asked may look at the session there.
        let clients = clients::showing(&self.client(), &exact(session))?;
        let Some(client) = clients.iter().max_by_key(|client| client.last_used) else {
            return Ok(PopupAnswer::NobodyToAsk);
        };
        let exit = self
            .client()
            .display_popup(command)
            .client(&client.name)
            .title(title)
            .size(Self::POPUP_WIDTH, height)
            .execute()?;
        Ok(PopupAnswer::from_exit(exit))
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
    fn a_popup_asks_on_the_client_of_the_session_that_was_used_last() {
        let responses = vec![
            "/dev/ttys004\t40\t$1\t20\t0\tattached,UTF-8\n/dev/ttys009\t90\t$1\t10\t0\tattached,UTF-8\n",
            "",
        ];
        let tmux = MockBackend::new().with_responses(responses);
        let ctx = Arc::new(MockContext::new(tmux.with_popup_exit(PopupAnswer::YES)));
        let backend = TmuxPtyBackend::new(Arc::clone(&ctx));

        let answer = backend
            .ask_in_popup(&PtyName::new("gmq/fix-foo"), " KOMRADE ", "ask", 12)
            .unwrap();

        assert_eq!(answer, PopupAnswer::Yes);
        let calls = ctx.backend().all_args();
        assert_eq!(
            calls[0],
            ["list-clients", "-F", clients::FORMAT, "-t", "=gmq/fix-foo:"]
        );
        assert_eq!(
            &calls[1][..4],
            ["display-popup", "-E", "-c", "/dev/ttys004"]
        );
    }

    #[test]
    fn only_the_exit_codes_of_an_answer_are_one() {
        let answer = |code| {
            let clients = "/dev/ttys004\t40\t$1\t20\t0\tattached,UTF-8\n";
            let tmux = MockBackend::new().with_responses(vec![clients, ""]);
            let ctx = Arc::new(MockContext::new(tmux.with_popup_exit(code)));
            TmuxPtyBackend::new(ctx)
                .ask_in_popup(&PtyName::new("gmq/fix-foo"), " KOMRADE ", "ask", 12)
                .unwrap()
        };

        assert_eq!(answer(PopupAnswer::YES), PopupAnswer::Yes);
        assert_eq!(answer(PopupAnswer::NO), PopupAnswer::No);
        // Another popup is open, tmux fails, a wrong argument, no such program, an interrupt.
        for other in [0, 1, 2, 127, 130] {
            assert_eq!(answer(other), PopupAnswer::NotAnswered, "{other}");
        }
        assert_eq!(PopupAnswer::from_exit(None), PopupAnswer::NotAnswered);
    }

    #[test]
    fn a_line_above_a_pane_is_text_and_goes_again() {
        let ctx = Arc::new(MockContext::new(
            MockBackend::new().with_responses(vec!["", "", ""]),
        ));
        let backend = TmuxPtyBackend::new(Arc::clone(&ctx));

        backend.show_above("%3", Some("100% of #12")).unwrap();
        backend.show_above("%3", None).unwrap();

        let set = |option: &str, value: &str| {
            ["set-option", "-w", "-t", "%3", option, value].map(String::from)
        };
        assert_eq!(
            ctx.backend().all_args(),
            [
                set("pane-border-format", " 100%% of ##12 "),
                set("pane-border-status", "top"),
                set("pane-border-status", "off"),
            ]
        );
    }

    #[test]
    fn a_session_nobody_shows_cannot_be_asked() {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout("")));
        let backend = TmuxPtyBackend::new(Arc::clone(&ctx));

        let answer = backend
            .ask_in_popup(&PtyName::new("gmq/fix-foo"), " KOMRADE ", "ask", 12)
            .unwrap();

        assert_eq!(answer, PopupAnswer::NobodyToAsk);
        assert_eq!(ctx.backend().all_args().len(), 1);
    }

    #[test]
    fn windows_are_grouped_by_session() {
        let lines = [
            "$1\twork\t1\t/git/work\t/git/work\t20\t0\teditor\t0\t1",
            "$2\tnotes\t0\t/git/notes\t\t10\t0\tzsh\t1\t",
            "$1\twork\t1\t/git/work\t/git/work\t20\t1\tserver\t1\t1",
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
                    started_by: StartedBy::NotKnown,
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
                    started_by: StartedBy::Komrade,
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
