//! The picker: what goes in, and what it asks for.

use std::path::PathBuf;

use komrade_control_api::StreamMessage;
use komrade_fleet_api::{Directory, DirectoryChange};
use komrade_review_api::{CheckPullRequests, CheckedBranch, Inbox, InboxChange};
use komrade_sessions_api::{
    EndSession, EndSessionError, EndSessionWithWorktree, SessionList, SessionListChange,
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
    /// Why the picker is there again, when what I chose in it failed.
    pub failed: Option<String>,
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

    /// Whether what was asked last is likely answered with a question, as `D` on a session with work in its worktree.
    fn may_ask_again(&self) -> bool {
        match &self.asked {
            Request::EndSessionWithWorktree(asked) => {
                asked.lose.is_none() && self.removal.action.is_forced()
            }
            _ => false,
        }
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
            failed,
        } = configuration;
        let here = Here {
            current_worktree,
            home,
        };
        let mut app = App::new(here, recent_count);
        app.status = failed;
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

    /// Why there is nothing to list, once that is known, and what closing the picker closes then.
    pub(crate) fn no_daemon(&self) -> Option<(&str, RunsIn)> {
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
                let choice = match self.live.no_daemon() {
                    Some(reason) => without_daemon(key, reason, self.runs_in),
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
    use crate::live::tests::{outside, session_at, snapshot, terminal};

    const LOGIN: &str = "/git/gmq/login";

    fn picker(runs_in: RunsIn) -> Picker {
        Picker::new(PickerConfiguration {
            current_worktree: None,
            home: None,
            recent: Vec::new(),
            recent_count: 0,
            new_session_in: None,
            runs_in,
            failed: None,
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
        picker.handle(Input::Tree(snapshot(outside(&[LOGIN]))));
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
        assert!(press(&mut picker, "s").is_empty());
    }

    #[test]
    fn the_build_directories_are_followed_once() {
        let mut picker = picker(RunsIn::Command);

        let first = picker.handle(Input::Tree(snapshot(outside(&[LOGIN]))));
        let again = picker.handle(Input::Tree(snapshot(outside(&[LOGIN]))));

        let of = BuildDirectoriesIn { factory: None };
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
}
