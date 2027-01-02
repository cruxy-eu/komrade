use std::path::{Path, PathBuf};

use komrade_pty::{PtyName, StartedBy};
use komrade_session::{Question, QuestionAnswer};

use crate::client::{Execute, Operations, whole_line, whole_lines};
use crate::{Context, TmuxError};

use super::{TmuxPtyBackend, clients, exact};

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
    /// Whom komrade renamed it for, the last time.
    pub renamed_for: Option<String>,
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

    /// The session option that says whom komrade renamed a session for.
    pub(super) const RENAMED_FOR: &str = "@komrade_session";

    const FORMAT: &str = "#{session_id}\t#{session_name}\t#{session_attached}\t#{session_path}\t#{@komrade_worktree}\t#{session_activity}\t#{window_index}\t#{window_name}\t#{window_active}\t#{@komrade_started}\t#{@komrade_session}";

    /// A tmux target for this session, whatever its name holds.
    pub(super) fn target(&self) -> String {
        format!("{}:", self.id)
    }

    /// `dir` without links in it, so one directory is not taken for two.
    pub(super) fn resolved(dir: &Path) -> PathBuf {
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
            let renamed_for = fields.next().filter(|whom| !whom.is_empty());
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
                    renamed_for: renamed_for.map(str::to_owned),
                    activity: activity.parse().unwrap_or(0),
                    windows: vec![window],
                }),
            }
        }
        sessions.sort_by(|a, b| a.name.cmp(&b.name));
        sessions
    }
}

impl<C: Context> TmuxPtyBackend<C> {
    /// How wide the popup of [`ask_in_popup`](Self::ask_in_popup) is.
    const POPUP_WIDTH: u16 = Question::COLUMNS + 2;

    /// Every session on the tmux server, by name, with its windows.
    pub(super) fn sessions(&self) -> Result<Vec<TmuxSession>, TmuxError> {
        let lines = whole_lines("the sessions", TmuxSession::FORMAT, |format| {
            let listed = self
                .client()
                .list_windows()
                .all()
                .format(format)
                .execute()?;
            Ok(listed.lines)
        })?;
        Ok(TmuxSession::parse(&lines))
    }

    /// The session that the pane `pane` (as `$TMUX_PANE` names it, `%3`)
    /// is in.
    pub(super) fn session_of_pane(&self, pane: &str) -> Result<PtyName, TmuxError> {
        let name = whole_line("the session of a pane", "#{session_name}", |format| {
            self.client().display_message(format).target(pane).execute()
        })?;
        Ok(PtyName::new(name))
    }

    /// The client that a command run from here acts on, as `switch-client` takes it: the one that shows the pane it runs
    /// in, or the one that was used last. It is never one that draws a [`TmuxStream`](super::TmuxStream), whoever has
    /// that open. `None` when no other client is attached.
    pub(super) fn current_client(&self) -> Result<Option<String>, TmuxError> {
        clients::of_the_user(&self.client())
    }

    /// Show `line` on the border above the pane `pane`, as `$TMUX_PANE` names it, in place of what it showed, or no
    /// border when there is none.
    pub(super) fn show_above(&self, pane: &str, line: Option<&str>) -> Result<(), TmuxError> {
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
    /// `session`, and wait for its answer: it exits with [`QuestionAnswer::YES`] or
    /// [`QuestionAnswer::NO`].
    pub(super) fn ask_in_popup(
        &self,
        session: &PtyName,
        title: &str,
        command: &str,
        height: u16,
    ) -> Result<QuestionAnswer, TmuxError> {
        // One that draws a stream counts too: whoever is asked may look at the session there.
        let clients = clients::showing(&self.client(), &exact(session))?;
        let Some(client) = clients.iter().max_by_key(|client| client.last_used) else {
            return Ok(QuestionAnswer::NobodyToAsk);
        };
        let exit = self
            .client()
            .display_popup(command)
            .client(&client.name)
            .title(title)
            .size(Self::POPUP_WIDTH, height)
            .execute()?;
        Ok(QuestionAnswer::from_exit(exit))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::MockBackend;
    use crate::client::with_end;

    #[test]
    fn a_popup_asks_on_the_client_of_the_session_that_was_used_last() {
        let responses = vec![
            "/dev/ttys004\t40\t$1\t20\t 7 \tattached,UTF-8\n/dev/ttys009\t90\t$1\t10\t 7 \tattached,UTF-8\n",
            "",
        ];
        let tmux = MockBackend::new().with_responses(responses);
        let ctx = Arc::new(MockContext::new(tmux.with_popup_exit(QuestionAnswer::YES)));
        let backend = TmuxPtyBackend::new(Arc::clone(&ctx));

        let answer = backend
            .ask_in_popup(&PtyName::new("gmq/fix-foo"), " KOMRADE ", "ask", 12)
            .unwrap();

        assert_eq!(answer, QuestionAnswer::Yes);
        let calls = ctx.backend().all_args();
        assert_eq!(
            calls[0],
            [
                "list-clients",
                "-F",
                &with_end(clients::FORMAT),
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

        assert_eq!(answer, QuestionAnswer::NobodyToAsk);
        assert_eq!(ctx.backend().all_args().len(), 1);
    }

    #[test]
    fn windows_are_grouped_by_session() {
        let lines = [
            "$1\twork\t1\t/git/work\t/git/work\t20\t0\teditor\t0\t1\ta1b2",
            "$2\tnotes\t0\t/git/notes\t\t10\t0\tzsh\t1\t\t",
            "$1\twork\t1\t/git/work\t/git/work\t20\t1\tserver\t1\t1\ta1b2",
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
                    renamed_for: None,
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
                    renamed_for: Some("a1b2".to_string()),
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
}
