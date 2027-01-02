//! The picker: what goes in, and what it asks for.

use std::path::PathBuf;

use komrade_control_api::StreamMessage;
use komrade_fleet_api::{Directory, DirectoryChange};
use komrade_review_api::{CheckPullRequests, CheckedBranch, Inbox, InboxChange};
use komrade_sessions_api::{
    EndSession, EndSessionError, EndSessionWithWorktree, Session, SessionList, SessionListChange,
};
use komrade_workspaces_api::{
    BuildDirectoriesIn, BuildSizeChange, BuildSizes, CleanBuildDirectories, Cleaned, RemoveClone,
    RemoveWorktree, RemoveWorktreeError, Removed, Tree, TreeChange,
};

use crate::app::{Action, App, Choice, Done, ToCheck};
use crate::key::Key;
use crate::live::{Followed, Live};
use crate::recent::PickerRecent;
use crate::removal::{Removal, Step};
use crate::rows::Here;

/// What the picker is opened with.
#[derive(Debug, Clone)]
pub struct PickerConfiguration {
    /// The worktree that the picker was opened in: its group is listed first, and a new session goes next to it.
    pub current_worktree: Option<PathBuf>,
    /// My home directory, which paths are shown below as `~`.
    pub home: Option<PathBuf>,
    /// What was opened before, most recent first.
    pub recent: Vec<PickerRecent>,
    /// How many of those are listed on top.
    pub recent_count: usize,
    /// Opens on the dialog that starts a session, in the project of this directory or the group that it would be
    /// listed in. Esc then quits.
    pub new_session_in: Option<PathBuf>,
    pub runs_in: RunsIn,
}

/// What closing the picker closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunsIn {
    /// A command, in a popup or in a shell.
    Command,
    /// The lobby, which may be the last tmux session in my terminal: closing it may close that.
    Lobby,
}

/// What goes into the picker.
#[derive(Debug)]
pub enum Input {
    Key(Key),
    Fleet(StreamMessage<Directory, DirectoryChange>),
    Tree(StreamMessage<Tree, TreeChange>),
    Sessions(StreamMessage<SessionList, SessionListChange>),
    Inbox(StreamMessage<Inbox, InboxChange>),
    BuildDirectories {
        of: BuildDirectoriesIn,
        message: StreamMessage<BuildSizes, BuildSizeChange>,
    },
    /// A live state is not followed now, for this reason. What it said stays.
    NotFollowed {
        what: Followed,
        reason: String,
    },
    /// What the tmux session `terminal` shows now.
    Preview {
        terminal: String,
        text: String,
    },
    /// What the daemon says to the request `ticket`.
    Answered {
        ticket: Ticket,
        answer: Answer,
    },
}

/// Names a request that waits for its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket(u64);

/// What the picker asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    /// Send `request` to the daemon, and hand its answer back with `ticket`.
    Ask { ticket: Ticket, request: Request },
    /// Follow what these build directories take, for as long as the picker is open.
    Measure(BuildDirectoriesIn),
    /// The picker is done: close it, and do this.
    Close(Choice),
}

/// An operation that the picker asks of the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Clean(CleanBuildDirectories),
    RemoveWorktree(RemoveWorktree),
    RemoveClone(RemoveClone),
    EndSession(EndSession),
    EndSessionWithWorktree(EndSessionWithWorktree),
    CheckPullRequests(CheckPullRequests),
}

/// What came of a [`Request`].
#[derive(Debug)]
pub enum Answer {
    /// Of cleaning. An error is what to show.
    Cleaned(Result<Cleaned, String>),
    /// Of removing a worktree or a clone.
    Removed(Result<Removed, RemoveWorktreeError>),
    /// Of ending a session, with its worktree or without.
    Ended(Result<(), EndSessionError>),
    /// Of asking the forges again. An error is what to show.
    PullRequestsChecked(Result<Vec<CheckedBranch>, String>),
    /// The daemon gave no answer of its own, for this reason.
    NotGiven { reason: String },
}

/// What waits for an answer.
#[derive(Debug)]
enum Waiting {
    Clean(Box<Action>),
    Removal(Box<Removing>),
    Check(ToCheck),
}

/// A removal under way, with what it asked last.
#[derive(Debug)]
struct Removing {
    removal: Removal,
    asked: Request,
}

impl Removing {
    fn answered(&mut self, answer: Answer) -> Step {
        self.removal.answered(&self.asked, answer)
    }

    /// Whether the answer to what was asked last may be a question. Ending a session alone is the last step.
    fn may_ask_again(&self) -> bool {
        !matches!(self.asked, Request::EndSession(_))
    }
}

/// The session picker, as state.
#[derive(Debug)]
pub struct Picker {
    pub(crate) app: App,
    live: Live,
    recent: Vec<PickerRecent>,
    runs_in: RunsIn,
    last_ticket: u64,
    waiting: Vec<(Ticket, Waiting)>,
    /// The build directories that were asked to be followed.
    measured: Vec<BuildDirectoriesIn>,
    /// Whether I read that closing the picker now leaves a deletion undone.
    said_unfinished: bool,
}

impl Picker {
    /// An empty picker, which waits for what the daemon says.
    pub fn new(configuration: PickerConfiguration) -> Self {
        let PickerConfiguration {
            current_worktree,
            home,
            recent,
            recent_count,
            new_session_in,
            runs_in,
        } = configuration;
        let here = Here {
            current_worktree,
            is_current_gone: false,
            home,
        };
        let mut app = App::new(here, recent_count);
        app.runs_in = runs_in;
        if let Some(directory) = new_session_in {
            app = app.new_session_in(directory);
        }
        Self {
            app,
            live: Live::default(),
            recent,
            runs_in,
            last_ticket: 0,
            waiting: Vec::new(),
            measured: Vec::new(),
            said_unfinished: false,
        }
    }

    /// The tmux session whose screen is shown next to the list, when one is selected.
    pub fn previewed(&self) -> Option<&str> {
        self.app.selected_tmux()
    }

    /// What I chose failed, for this reason: the picker is there again, as it was.
    pub fn failed(&mut self, reason: String) {
        self.app.failed(reason);
    }

    /// The session that I described was made, and did not open for this reason.
    pub fn made(&mut self, session: Session, reason: String) {
        self.app.made(session, reason);
    }

    /// Why there is nothing to list, once that is known, and what closing the picker closes then. What I am typing or
    /// am asked stays, with that reason below it.
    pub(crate) fn no_daemon(&self) -> Option<(&str, RunsIn)> {
        if self.app.mode.takes_the_keys() {
            return None;
        }
        self.live.no_daemon().map(|reason| (reason, self.runs_in))
    }

    /// Why what is listed may be old, or not whole.
    pub(crate) fn trouble(&self) -> Option<&str> {
        self.live.trouble()
    }

    /// Takes one input in, and says what to do.
    pub fn handle(&mut self, input: Input) -> Vec<Effect> {
        match input {
            Input::Key(key) => {
                let choice = match self.no_daemon() {
                    Some((reason, runs_in)) => without_daemon(key, reason, runs_in),
                    None if self.is_way_out(key) => Some(Choice::Shell),
                    None => self.app.handle_key(key),
                };
                if let Some(choice) = choice {
                    return self.close(key, choice);
                }
                return self.ask();
            }
            Input::Preview { terminal, text } => {
                self.app.set_preview(terminal, text);
                return Vec::new();
            }
            Input::Answered { ticket, answer } => return self.answered(ticket, answer),
            Input::Fleet(message) => self.live.fleet(message),
            Input::Tree(message) => self.live.tree(message),
            Input::Sessions(message) => self.live.sessions(message),
            Input::Inbox(message) => self.live.inbox(message),
            Input::BuildDirectories { of, message } => self.live.sizes(of, message),
            Input::NotFollowed { what, reason } => self.live.refused(what, reason),
        }
        if let Some(data) = self.live.data(&self.recent) {
            self.app.set_data(data);
        }
        let wanted = self.live.to_measure();
        self.measured.retain(|held| wanted.contains(held));
        let new: Vec<BuildDirectoriesIn> = wanted
            .into_iter()
            .filter(|wanted| !self.measured.contains(wanted))
            .collect();
        self.measured.extend(new.iter().cloned());
        new.into_iter().map(Effect::Measure).collect()
    }

    /// Whether `key` gives me my shell in place of the lobby, which it does whatever the daemon says.
    fn is_way_out(&self, key: Key) -> bool {
        self.runs_in == RunsIn::Lobby && key == Key::Char('s') && !self.app.mode.takes_the_keys()
    }

    /// Closes the picker, unless a deletion has yet to ask the daemon for its last step: nobody would, once the picker
    /// is gone. That is said once.
    fn close(&mut self, key: Key, choice: Choice) -> Vec<Effect> {
        let unfinished = self.unfinished().join(", ");
        if unfinished.is_empty() || key == Key::Interrupt || self.said_unfinished {
            return vec![Effect::Close(choice)];
        }
        self.said_unfinished = true;
        self.app.status = Some(format!(
            "still at deleting {unfinished}; press it again to leave now, and it may stay"
        ));
        Vec::new()
    }

    /// What is to be deleted, and may take another step.
    fn unfinished(&self) -> Vec<&str> {
        let mut names = Vec::new();
        for (_, waiting) in &self.waiting {
            match waiting {
                Waiting::Check(check) => names.extend(check.names()),
                Waiting::Removal(removing) if removing.may_ask_again() => {
                    names.push(removing.removal.action.name());
                }
                Waiting::Removal(_) | Waiting::Clean(_) => {}
            }
        }
        names
    }

    /// Asks for what I just agreed to.
    fn ask(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        for check in self.app.take_checks() {
            let request = Request::CheckPullRequests(CheckPullRequests {
                branches: check.branches(),
            });
            effects.push(self.wait(Waiting::Check(check), request));
        }
        for action in self.app.take_actions() {
            let effect = match &action {
                Action::Clean { worktree, .. } => {
                    let clean = CleanBuildDirectories {
                        path: worktree.clone(),
                    };
                    self.wait(Waiting::Clean(Box::new(action)), Request::Clean(clean))
                }
                _ => {
                    let Some((removal, asked)) = Removal::begin(action) else {
                        continue;
                    };
                    let request = asked.clone();
                    let removing = Box::new(Removing { removal, asked });
                    self.wait(Waiting::Removal(removing), request)
                }
            };
            effects.push(effect);
        }
        effects
    }

    fn wait(&mut self, waiting: Waiting, request: Request) -> Effect {
        self.last_ticket += 1;
        let ticket = Ticket(self.last_ticket);
        self.waiting.push((ticket, waiting));
        Effect::Ask { ticket, request }
    }

    fn answered(&mut self, ticket: Ticket, answer: Answer) -> Vec<Effect> {
        let Some(at) = self.waiting.iter().position(|(held, _)| *held == ticket) else {
            return Vec::new();
        };
        let waited = self.waiting.remove(at).1;
        if self.said_unfinished {
            self.app.status = None;
        }
        let effects = self.goes_on(waited, answer);
        if self.unfinished().is_empty() {
            self.said_unfinished = false;
        }
        effects
    }

    /// What follows on `answer` to what `waited` for it.
    fn goes_on(&mut self, waited: Waiting, answer: Answer) -> Vec<Effect> {
        match waited {
            Waiting::Clean(action) => {
                let result = match answer {
                    Answer::Cleaned(result) => result.map(Done::Freed),
                    Answer::NotGiven { reason } => Err(reason),
                    _ => Err("the daemon answered something else".to_owned()),
                };
                self.app.finish(&action, result);
                Vec::new()
            }
            Waiting::Check(check) => {
                let checked = match answer {
                    Answer::PullRequestsChecked(checked) => checked,
                    Answer::NotGiven { reason } => Err(reason),
                    _ => Err("the daemon answered something else".to_owned()),
                };
                self.app.checked(check, checked);
                self.ask()
            }
            Waiting::Removal(mut removing) => match removing.answered(answer) {
                Step::Ask(request) => {
                    removing.asked = request.clone();
                    vec![self.wait(Waiting::Removal(removing), request)]
                }
                Step::Finished(result) => {
                    let Removing { removal, asked } = *removing;
                    let left_running = match (&result, removal.removes(&asked)) {
                        (Ok(_), Some(gone)) => self.live.left_running_in(&gone),
                        _ => Vec::new(),
                    };
                    self.app.finish(&removal.action, result);
                    self.app.say_left_running(&left_running);
                    Vec::new()
                }
            },
        }
    }
}

/// What `key` does while there is no daemon. Whoever opened the picker as a command has read why, and closes it. In the
/// lobby it stays until the daemon is there, unless I say otherwise.
fn without_daemon(key: Key, reason: &str, runs_in: RunsIn) -> Option<Choice> {
    match (runs_in, key) {
        (RunsIn::Command, _) => Some(Choice::NoDaemon {
            reason: reason.to_owned(),
        }),
        (RunsIn::Lobby, Key::Char('s')) => Some(Choice::Shell),
        (RunsIn::Lobby, Key::Char('q') | Key::Esc | Key::Interrupt) => Some(Choice::Quit),
        (RunsIn::Lobby, _) => None,
    }
}

#[cfg(test)]
mod tests {
    use komrade_sessions_api::{StartedBy, WorkToLose};

    use super::*;
    use crate::app::Mode;
    use crate::live::tests::{fleet, in_gmq, session_at, snapshot, terminal};
    use komrade_workspaces_api::TreeSearch;

    const LOGIN: &str = "/git/gmq/login";

    fn picker(runs_in: RunsIn) -> Picker {
        Picker::new(PickerConfiguration {
            current_worktree: None,
            home: None,
            recent: Vec::new(),
            recent_count: 0,
            new_session_in: None,
            runs_in,
        })
    }

    fn refuse(picker: &mut Picker) {
        for what in [Followed::Fleet, Followed::Tree, Followed::Sessions] {
            let reason = "no daemon".to_owned();
            picker.handle(Input::NotFollowed { what, reason });
        }
    }

    /// A picker with one session, on whose row the cursor is, and a tmux session of mine below its directory.
    fn with_a_session() -> Picker {
        let mut picker = picker(RunsIn::Command);
        refuse(&mut picker);
        picker.handle(Input::Fleet(snapshot(fleet())));
        picker.handle(Input::Tree(snapshot(in_gmq(&[LOGIN]))));
        picker.handle(Input::Sessions(snapshot(SessionList {
            sessions: vec![session_at(LOGIN)],
            terminals: vec![terminal(
                "notes",
                "/git/gmq/login/docs",
                StartedBy::NotKnown,
            )],
        })));
        picker
    }

    fn press(picker: &mut Picker, keys: &str) -> Vec<Effect> {
        let mut effects = Vec::new();
        for key in keys.chars() {
            effects = picker.handle(Input::Key(Key::Char(key)));
        }
        effects
    }

    fn asked(effects: Vec<Effect>) -> (Ticket, Request) {
        match <[Effect; 1]>::try_from(effects) {
            Ok([Effect::Ask { ticket, request }]) => (ticket, request),
            other => panic!("it asks one thing: {other:?}"),
        }
    }

    #[test]
    fn without_a_daemon_any_key_closes_the_command_and_says_why() {
        let mut picker = picker(RunsIn::Command);
        refuse(&mut picker);

        let effects = picker.handle(Input::Key(Key::Char('j')));

        let reason = "no daemon".to_owned();
        assert_eq!(effects, [Effect::Close(Choice::NoDaemon { reason })]);
    }

    #[test]
    fn without_a_daemon_the_lobby_stays_offers_a_shell_and_lists_once_it_is_there() {
        let mut picker = picker(RunsIn::Lobby);
        refuse(&mut picker);

        assert!(press(&mut picker, "j").is_empty());
        assert_eq!(press(&mut picker, "s"), [Effect::Close(Choice::Shell)]);
        assert_eq!(press(&mut picker, "q"), [Effect::Close(Choice::Quit)]);

        picker.handle(Input::Sessions(snapshot(SessionList::default())));
        assert!(picker.no_daemon().is_none());
        assert_eq!(press(&mut picker, "s"), [Effect::Close(Choice::Shell)]);
        assert!(press(&mut picker, "/s").is_empty());
    }

    #[test]
    fn the_build_directories_are_followed_once() {
        let mut picker = picker(RunsIn::Command);

        let first = picker.handle(Input::Tree(snapshot(in_gmq(&[LOGIN]))));
        let again = picker.handle(Input::Tree(snapshot(in_gmq(&[LOGIN]))));

        let of = BuildDirectoriesIn {
            project: "gmq".parse().unwrap(),
        };
        assert_eq!(first, [Effect::Measure(of)]);
        assert!(again.is_empty());
    }

    #[test]
    fn shift_d_takes_two_steps_and_closing_between_them_is_asked_about_once() {
        let mut picker = with_a_session();
        let (ticket, request) = asked(press(&mut picker, "Dy"));
        assert!(matches!(
            request,
            Request::EndSessionWithWorktree(EndSessionWithWorktree { lose: None, .. })
        ));

        assert!(press(&mut picker, "q").is_empty());
        let said = picker.app.status.clone().unwrap();
        assert!(said.starts_with("still at deleting login"), "{said}");

        let lose = WorkToLose {
            uncommitted: 1,
            ..WorkToLose::default()
        };
        let answer = Answer::Ended(Err(EndSessionError::WorkWouldBeLost {
            directory: LOGIN.into(),
            lose: Box::new(lose.clone()),
        }));
        let (ticket, request) = asked(picker.handle(Input::Answered { ticket, answer }));
        assert!(matches!(
            request,
            Request::EndSessionWithWorktree(end) if end.lose == Some(lose)
        ));
        let answer = Answer::Ended(Ok(()));
        assert!(picker.handle(Input::Answered { ticket, answer }).is_empty());

        assert_eq!(
            picker.app.notice.as_deref(),
            Some("deleted login; the tmux session notes runs on in the directory that is gone")
        );
        assert_eq!(press(&mut picker, "q"), [Effect::Close(Choice::Quit)]);
    }

    #[test]
    fn a_daemon_that_gives_no_answer_is_said_on_the_row() {
        let mut picker = with_a_session();
        let (ticket, _) = asked(press(&mut picker, "dy"));

        let reason = "the daemon stopped".to_owned();
        let answer = Answer::NotGiven { reason };
        picker.handle(Input::Answered { ticket, answer });

        let said = picker.app.status.clone().unwrap();
        assert!(said.contains("the daemon stopped"), "{said}");
    }

    fn after(picker: &mut Picker, tree: Tree) {
        let effects = picker.handle(Input::Tree(snapshot(tree)));
        let asks = |effect: &Effect| !matches!(effect, Effect::Measure(_));
        assert!(!effects.iter().any(asks), "{effects:?}");
    }

    fn searched(search: TreeSearch, paths: &[&str]) -> Tree {
        Tree {
            search,
            ..in_gmq(paths)
        }
    }

    #[test]
    fn a_prompt_that_is_typed_while_the_worktrees_come_in_stays_in_the_dialog() {
        for current in [Some("/git/gmq/0.19/main"), None] {
            let mut picker = Picker::new(PickerConfiguration {
                current_worktree: current.map(Into::into),
                home: None,
                recent: Vec::new(),
                recent_count: 0,
                new_session_in: Some("/git/gmq/0.19/main".into()),
                runs_in: RunsIn::Command,
            });
            let list = || SessionList {
                sessions: vec![session_at(LOGIN)],
                terminals: Vec::new(),
            };
            let mut typed = "make it ready dy".split_inclusive(' ');
            let mut types = |picker: &mut Picker| {
                let effects = press(picker, typed.next().unwrap());
                assert!(effects.is_empty(), "{effects:?}");
            };

            types(&mut picker);
            refuse(&mut picker);
            picker.handle(Input::Sessions(snapshot(list())));
            after(&mut picker, searched(TreeSearch::First, &[]));
            types(&mut picker);
            let whole = searched(TreeSearch::Done, &[LOGIN, "/git/gmq/0.19/main"]);
            after(&mut picker, whole);
            types(&mut picker);
            // The daemon starts again, and knows nothing yet.
            after(&mut picker, searched(TreeSearch::First, &[]));
            types(&mut picker);

            let created = picker.handle(Input::Key(Key::Enter));
            let [Effect::Close(Choice::Create { cwd, prompt })] = &created[..] else {
                panic!("a session starts: {created:?}");
            };
            assert_eq!(cwd, std::path::Path::new("/git/gmq/0.19/main"));
            assert_eq!(prompt, "make it ready dy");
        }
    }

    #[test]
    fn a_search_that_is_typed_while_the_worktrees_come_in_stays_a_search() {
        let mut picker = with_a_session();

        press(&mut picker, "/lo");
        after(&mut picker, searched(TreeSearch::First, &[]));
        let effects = press(&mut picker, "gin dy");

        assert!(effects.is_empty());
        assert_eq!(picker.app.query, "login dy");
        assert_eq!(picker.app.mode, Mode::Search);
    }

    #[test]
    fn a_question_that_is_open_is_about_the_same_row_when_the_list_changes() {
        let mut picker = with_a_session();

        press(&mut picker, "d");
        after(&mut picker, searched(TreeSearch::Done, &["/git/gmq/a"]));
        let (_, request) = asked(press(&mut picker, "y"));

        assert!(matches!(
            request,
            Request::EndSessionWithWorktree(end) if end.id.as_str() == LOGIN
        ));
    }

    #[test]
    fn every_deletion_that_may_take_another_step_is_asked_about_before_the_picker_closes() {
        let two = &[LOGIN, "/git/gmq/main"];
        for keys in ["dy", "Dy"] {
            let mut picker = picker(RunsIn::Command);
            refuse(&mut picker);
            picker.handle(Input::Sessions(snapshot(SessionList::default())));
            picker.handle(Input::Tree(snapshot(in_gmq(two))));
            let effects = press(&mut picker, &format!("  {keys}"));
            assert_eq!(effects.len(), 2);

            assert!(press(&mut picker, "q").is_empty(), "{keys}");
            let said = picker.app.status.clone().unwrap();
            assert!(said.contains("login") && said.contains("main"), "{said}");
            assert_eq!(press(&mut picker, "q"), [Effect::Close(Choice::Quit)]);
        }
    }

    fn opened_for(directory: &str) -> Picker {
        Picker::new(PickerConfiguration {
            current_worktree: None,
            home: None,
            recent: Vec::new(),
            recent_count: 0,
            new_session_in: Some(directory.into()),
            runs_in: RunsIn::Command,
        })
    }

    fn lists(picker: &mut Picker, sessions: Vec<Session>) {
        let terminals = Vec::new();
        let list = SessionList {
            sessions,
            terminals,
        };
        picker.handle(Input::Sessions(snapshot(list)));
    }

    #[test]
    fn a_search_that_i_am_typing_when_the_daemon_turns_out_silent_closes_nothing() {
        for runs_in in [RunsIn::Command, RunsIn::Lobby] {
            let mut picker = picker(runs_in);
            press(&mut picker, "/fix");
            refuse(&mut picker);

            assert!(press(&mut picker, " session").is_empty());

            assert_eq!(picker.app.query, "fix session");
            assert!(picker.no_daemon().is_none());
            picker.handle(Input::Key(Key::Esc));
            assert!(picker.no_daemon().is_some());
        }
    }

    #[test]
    fn a_new_session_goes_in_no_project_next_door_while_its_own_may_come_in() {
        let mut picker = opened_for("/git/cruxy/komrade");
        refuse(&mut picker);
        lists(&mut picker, vec![session_at("/git/cruxy/hq")]);
        press(&mut picker, "fix inbox");
        for search in [TreeSearch::First, TreeSearch::Again] {
            after(&mut picker, searched(search, &[]));
            assert!(picker.handle(Input::Key(Key::Enter)).is_empty());
        }

        let own = &["/git/cruxy/komrade/main"];
        after(&mut picker, searched(TreeSearch::First, own));
        let created = picker.handle(Input::Key(Key::Enter));

        assert!(
            matches!(&created[..], [Effect::Close(Choice::Create { cwd, .. })] if cwd == std::path::Path::new(own[0])),
            "{created:?}"
        );
    }

    #[test]
    fn the_dialog_goes_on_from_another_worktree_when_its_own_is_gone() {
        let current = Some("/git/gmq/main".into());
        for current_worktree in [None, current] {
            let mut picker = Picker::new(PickerConfiguration {
                current_worktree,
                home: None,
                recent: Vec::new(),
                recent_count: 0,
                new_session_in: None,
                runs_in: RunsIn::Command,
            });
            refuse(&mut picker);
            lists(&mut picker, Vec::new());
            after(&mut picker, in_gmq(&["/git/gmq/main", LOGIN]));

            press(&mut picker, "nfix inbox");
            after(&mut picker, in_gmq(&[LOGIN]));
            let created = picker.handle(Input::Key(Key::Enter));

            let [Effect::Close(Choice::Create { cwd, prompt })] = &created[..] else {
                panic!("a session starts: {created:?}");
            };
            assert_eq!(cwd, std::path::Path::new(LOGIN));
            assert_eq!(prompt, "fix inbox");
        }
    }

    #[test]
    fn a_restart_of_the_daemon_keeps_the_row_i_am_on_and_the_marks() {
        let all = &["/git/gmq/a", "/git/gmq/b", "/git/gmq/c"];
        let mut picker = picker(RunsIn::Command);
        refuse(&mut picker);
        lists(&mut picker, Vec::new());
        after(&mut picker, in_gmq(all));
        press(&mut picker, "  ");

        after(&mut picker, searched(TreeSearch::First, &[]));
        assert!(picker.handle(Input::Key(Key::Enter)).is_empty());
        after(&mut picker, searched(TreeSearch::First, &all[..1]));
        assert!(picker.handle(Input::Key(Key::Enter)).is_empty());
        assert!(press(&mut picker, "dy").is_empty(), "not all are listed");
        after(&mut picker, in_gmq(all));

        assert_eq!(picker.app.marked_count(), 2);
        let opened = picker.handle(Input::Key(Key::Enter));
        let third = Choice::OpenWorktree("/git/gmq/c".into());
        assert_eq!(opened, [Effect::Close(third)]);

        after(&mut picker, searched(TreeSearch::First, &[]));
        after(&mut picker, in_gmq(&all[1..2]));
        assert_eq!(picker.app.marked_count(), 1);
        assert!(picker.app.selected_row().is_some(), "it did not come back");
    }

    #[test]
    fn a_new_session_is_described_while_the_row_i_am_on_is_missing() {
        let all = &["/git/gmq/a", "/git/gmq/b"];
        // On the first worktree, on a session, and on the header of the group.
        for (sessions, keys) in [(vec![], ""), (vec![session_at(all[0])], ""), (vec![], "g")] {
            for opens in [Key::Char('n'), Key::Enter] {
                if opens == Key::Enter && keys != "g" {
                    continue;
                }
                let mut picker = picker(RunsIn::Lobby);
                refuse(&mut picker);
                lists(&mut picker, sessions.clone());
                after(&mut picker, in_gmq(all));
                press(&mut picker, keys);
                after(&mut picker, searched(TreeSearch::First, &[]));
                lists(&mut picker, Vec::new());

                assert!(picker.handle(Input::Key(opens)).is_empty());
                assert!(press(&mut picker, "fix session dy").is_empty());
                assert!(picker.handle(Input::Key(Key::Enter)).is_empty());
                after(&mut picker, in_gmq(all));
                let created = picker.handle(Input::Key(Key::Enter));

                let [Effect::Close(Choice::Create { cwd, prompt })] = &created[..] else {
                    panic!("a session starts: {created:?}");
                };
                assert!(cwd.starts_with("/git/gmq"), "{cwd:?}");
                assert_eq!(prompt, "fix session dy");
            }
        }
    }

    #[test]
    fn a_new_session_in_no_chosen_place_starts_in_the_first_project_once_i_agree() {
        for is_empty_list_there in [false, true] {
            let mut picker = picker(RunsIn::Lobby);
            if is_empty_list_there {
                refuse(&mut picker);
                lists(&mut picker, Vec::new());
                after(&mut picker, searched(TreeSearch::First, &[]));
            }

            assert!(press(&mut picker, "nfix d").is_empty());
            refuse(&mut picker);
            picker.handle(Input::Fleet(snapshot(fleet())));
            lists(&mut picker, Vec::new());
            after(&mut picker, searched(TreeSearch::First, &[LOGIN]));
            assert!(press(&mut picker, "y").is_empty());
            assert!(picker.handle(Input::Key(Key::Enter)).is_empty());
            let said = picker.app.status.clone().unwrap_or_default();
            assert!(said.contains("still looked for"), "{said}");
            after(&mut picker, in_gmq(&[LOGIN]));
            assert!(picker.handle(Input::Key(Key::Enter)).is_empty());
            let said = picker.app.status.clone().unwrap_or_default();
            assert!(said.contains("in gmq;"), "{said}");
            after(&mut picker, in_gmq(&[LOGIN]));
            let created = picker.handle(Input::Key(Key::Enter));

            let [Effect::Close(Choice::Create { cwd, prompt })] = &created[..] else {
                panic!("a session starts: {created:?}");
            };
            assert_eq!(cwd, std::path::Path::new(LOGIN));
            assert_eq!(prompt, "fix dy");
        }
    }

    #[test]
    fn a_new_session_from_a_search_without_matches_asks_only_when_i_am_in_no_worktree() {
        for (current_worktree, asks) in [(None, true), (Some(LOGIN.into()), false)] {
            let mut picker = Picker::new(PickerConfiguration {
                current_worktree,
                home: None,
                recent: Vec::new(),
                recent_count: 0,
                new_session_in: None,
                runs_in: RunsIn::Command,
            });
            refuse(&mut picker);
            lists(&mut picker, Vec::new());
            after(&mut picker, in_gmq(&[LOGIN]));
            press(&mut picker, "/zzz");
            picker.handle(Input::Key(Key::Enter));

            press(&mut picker, "nfix inbox");
            if asks {
                assert!(picker.handle(Input::Key(Key::Enter)).is_empty());
            }
            let created = picker.handle(Input::Key(Key::Enter));

            assert!(
                matches!(&created[..], [Effect::Close(Choice::Create { cwd, .. })] if cwd == std::path::Path::new(LOGIN)),
                "{created:?}"
            );
        }
    }

    #[test]
    fn what_i_type_for_a_new_session_on_a_tmux_session_stays_in_the_dialog() {
        for is_missing in [false, true] {
            let tmux = || SessionList {
                sessions: Vec::new(),
                terminals: vec![terminal("notes", "/home/notes", StartedBy::NotKnown)],
            };
            let mut picker = picker(RunsIn::Lobby);
            refuse(&mut picker);
            picker.handle(Input::Sessions(snapshot(tmux())));
            after(&mut picker, in_gmq(&[LOGIN]));
            press(&mut picker, "G");
            assert_eq!(picker.previewed(), Some("notes"));
            if is_missing {
                after(&mut picker, searched(TreeSearch::First, &[]));
                lists(&mut picker, Vec::new());
                assert_eq!(picker.previewed(), None);
            }

            assert!(press(&mut picker, "nfix d").is_empty());
            picker.handle(Input::Sessions(snapshot(tmux())));
            after(&mut picker, in_gmq(&[LOGIN]));
            assert!(press(&mut picker, "y").is_empty());
            assert!(picker.handle(Input::Key(Key::Enter)).is_empty());

            let said = picker.app.status.clone().unwrap_or_default();
            assert!(said.contains("no place"), "{said}");
            assert!(
                matches!(&picker.app.mode, Mode::Create { input, .. } if input == "fix dy"),
                "{:?}",
                picker.app.mode
            );
            picker.handle(Input::Key(Key::Esc));
            assert_eq!(picker.app.mode, Mode::Normal);
        }
    }

    #[test]
    fn a_key_for_the_row_that_is_missing_says_why_nothing_happens() {
        let mut picker = picker(RunsIn::Command);
        refuse(&mut picker);
        lists(&mut picker, Vec::new());
        after(&mut picker, in_gmq(&[LOGIN]));
        after(&mut picker, searched(TreeSearch::First, &[]));

        for key in ["d", "D", "x", " ", "m"] {
            assert!(press(&mut picker, key).is_empty(), "{key}");
            let said = picker.app.status.clone().unwrap_or_default();
            assert!(said.contains("still looked for"), "{key}: {said}");
            assert_eq!(picker.app.mode, Mode::Normal, "{key}");
        }
        after(&mut picker, in_gmq(&[LOGIN]));
        press(&mut picker, "d");
        assert!(matches!(picker.app.mode, Mode::Confirm(_)));
    }

    #[test]
    fn a_session_that_was_made_and_did_not_open_is_opened_and_not_made_again() {
        let mut picker = with_a_session();
        press(&mut picker, "nfix inbox");
        let created = picker.handle(Input::Key(Key::Enter));
        assert!(matches!(
            created[..],
            [Effect::Close(Choice::Create { .. })]
        ));

        let made = session_at("/git/gmq/fix-inbox");
        picker.made(made.clone(), "no tmux client".to_owned());
        assert_eq!(picker.app.status.as_deref(), Some("no tmux client"));
        let opened = picker.handle(Input::Key(Key::Enter));
        assert_eq!(opened, [Effect::Close(Choice::Open(Box::new(made)))]);

        press(&mut picker, " again");
        let other = picker.handle(Input::Key(Key::Enter));
        assert!(
            matches!(&other[..], [Effect::Close(Choice::Create { prompt, .. })] if prompt == "fix inbox again"),
            "{other:?}"
        );
    }

    #[cfg(feature = "ui")]
    mod drawn {
        use super::*;

        /// What is drawn, line by line.
        fn drawn(picker: &Picker) -> String {
            let backend = ratatui::backend::TestBackend::new(160, 24);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            let draws = terminal.draw(|frame| crate::ui::render(picker, frame));
            draws.unwrap();
            let buffer = terminal.backend().buffer();
            let line = |y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            };
            let lines: Vec<String> = (0..buffer.area.height).map(line).collect();
            lines.join("\n")
        }

        #[test]
        fn the_first_list_after_a_rest_is_there_at_once_and_says_that_it_is_looked_at_again() {
            let mut picker = picker(RunsIn::Command);
            refuse(&mut picker);
            picker.handle(Input::Fleet(snapshot(Directory {
                this_machine: "laptop".parse().unwrap(),
                me: "tom".parse().unwrap(),
                machines: Vec::new(),
                factories: Vec::new(),
                projects: Vec::new(),
                mesh: komrade_fleet_api::Mesh::Local,
            })));
            picker.handle(Input::Inbox(snapshot(Inbox::default())));
            picker.handle(Input::Sessions(snapshot(SessionList::default())));

            after(&mut picker, searched(TreeSearch::Again, &[LOGIN]));
            let known = drawn(&picker);
            let chosen = picker.handle(Input::Key(Key::Enter));
            picker.failed("`/git/gmq/login`: it is gone".to_owned());
            let failed = drawn(&picker);
            after(&mut picker, searched(TreeSearch::Done, &["/git/gmq/main"]));
            let whole = drawn(&picker);

            assert!(known.contains("looking again"), "{known}");
            assert!(known.contains("login"), "{known}");
            assert_eq!(chosen, [Effect::Close(Choice::OpenWorktree(LOGIN.into()))]);
            assert!(failed.contains("it is gone"), "{failed}");
            assert!(failed.contains("login  "), "it is there again: {failed}");
            assert!(!whole.contains("looking"), "{whole}");
            assert!(whole.contains("main  "), "{whole}");
        }

        #[test]
        fn while_the_daemon_says_nothing_the_lobby_has_its_way_to_a_shell() {
            let mut picker = picker(RunsIn::Lobby);

            assert!(drawn(&picker).contains("a shell"));
            assert_eq!(press(&mut picker, "s"), [Effect::Close(Choice::Shell)]);

            let mut command = super::picker(RunsIn::Command);
            assert!(press(&mut command, "s").is_empty());
        }

        #[test]
        fn what_i_type_in_the_dialog_closes_nothing_when_there_is_no_daemon() {
            let mut picker = with_a_session();
            press(&mut picker, "n");
            let mut fresh = Picker::new(PickerConfiguration {
                current_worktree: None,
                home: None,
                recent: Vec::new(),
                recent_count: 0,
                new_session_in: Some(LOGIN.into()),
                runs_in: RunsIn::Command,
            });

            for picker in [&mut picker, &mut fresh] {
                refuse(picker);
                assert!(press(picker, "make it").is_empty());
                assert!(drawn(picker).contains("no daemon"));
            }
            let quits = fresh.handle(Input::Key(Key::Esc));
            assert_eq!(quits, [Effect::Close(Choice::Quit)]);
        }

        #[test]
        fn why_something_is_missing_is_said_next_to_the_hints_and_the_search() {
            let mut picker = with_a_session();
            // The daemon goes, and what it said stays.
            refuse(&mut picker);
            press(&mut picker, "/log");
            picker.handle(Input::Key(Key::Enter));

            let drawn = drawn(&picker);

            for said in ["no daemon", "/log", "may be old", "force delete"] {
                assert!(drawn.contains(said), "{said}: {drawn}");
            }
        }

        #[test]
        fn the_question_says_which_tmux_session_ends_with_a_worktree_and_which_runs_on() {
            let asks_with = |terminals| {
                let mut picker = picker(RunsIn::Command);
                refuse(&mut picker);
                let sessions = Vec::new();
                let list = SessionList {
                    sessions,
                    terminals,
                };
                picker.handle(Input::Sessions(snapshot(list)));
                picker.handle(Input::Tree(snapshot(in_gmq(&[LOGIN]))));
                press(&mut picker, "d");
                drawn(&picker)
            };

            let nothing = asks_with(vec![]);
            let shell = asks_with(vec![terminal("gmq/login", LOGIN, StartedBy::Komrade)]);
            let mine = asks_with(vec![terminal("notes", LOGIN, StartedBy::NotKnown)]);

            assert!(nothing.contains("the worktree goes "), "{nothing}");
            assert!(!nothing.contains("and the tmux session"), "{nothing}");
            let ends = "the worktree and the tmux session gmq/login go";
            assert!(shell.contains(ends), "{shell}");
            let runs_on = "runs on in tmux: notes";
            assert!(mine.contains(runs_on), "{mine}");
            assert!(mine.contains("the worktree goes "), "{mine}");
        }
    }
}
