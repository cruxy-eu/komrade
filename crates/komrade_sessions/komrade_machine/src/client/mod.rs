use crate::attached::AttachedPty;
use crate::config::Config;
use crate::prelude::*;
use crate::worktree::WorktreeManager;
use komrade_git::GitBackend;
use komrade_pty::PtyBackend;
use komrade_session::{AgentStatusChange, AskedBy, Seat, SessionStore, SessionsEvent};
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

mod run;
pub use run::KeptSession;

pub use komrade_session::{Caller, Lobby};

mod remove;
pub use remove::{RemoveSessionError, RemoveSessionOpts, RemoveSessionOutput};

mod prune;
pub use prune::PruneSessionsError;

mod start;
pub use start::{MadeWorktree, StartSessionError, StartSessionOpts, StartSessionOutput};

mod handed;
use handed::Places;
pub use handed::{
    ChangedSession, EndAllError, EndAllOpts, EndSessionError, KeepPlacesError, RenameSessionError,
    SetMainSessionError, StartInDirectoryError, StartInDirectoryOpts,
};

mod open;
pub use open::{OpenMode, OpenSessionError, OpenSessionOpts, OpenSessionOutput};

mod terminal;
pub use terminal::{
    AnnounceError, EndShellsError, HeldTerminal, OpenShellError, OpenTerminalError, RunningSession,
    ShowIn, TypeLineError,
};

mod list;
pub use list::{ListSessionsError, ListSessionsOpts, ListSessionsOutput, SessionEntry};

mod windows;
pub use windows::SessionWindowError;

mod conversation;
pub use conversation::KeepConversationError;
mod orphan;
pub use orphan::OrphanSessionError;

#[derive(thiserror::Error, Debug)]
pub enum ClientError {
    #[error("Failed to load configuration")]
    ConfigFailed,
    #[error("Failed to open git repository")]
    GitFailed,
}

/// Core context providing access to config, git, sessions, PTYs, and where the user sits.
pub trait Context {
    type Git: GitBackend;
    type Sessions: SessionStore;
    type Pty: PtyBackend;
    type Seat: Seat;

    fn config(&self) -> &Config;
    fn git(&self) -> Result<&Self::Git, GitUnavailable>;
    fn sessions(&self) -> &Self::Sessions;
    fn pty(&self) -> Option<&Self::Pty>;
    fn seat(&self) -> &Self::Seat;
    fn worktrees(&self) -> Result<WorktreeManager<'_, &Self::Git>, WorktreesUnavailable>;

    /// Hears what happened to a session, once it did. Nobody does unless a context says who.
    fn tell(&self, _event: SessionsEvent) {}
}

#[derive(thiserror::Error, Debug)]
#[error("Git repository not available")]
pub struct GitUnavailable;
#[derive(thiserror::Error, Debug)]
#[error("worktrees not available")]
pub struct WorktreesUnavailable;

/// The komrade client.
pub struct Client<C: Context> {
    context: C,
    /// Whose each directory is, as was stated last.
    places: RwLock<Places>,
}

impl<C: Context> Client<C> {
    /// The client over `context`, which holds what it works with: git, the
    /// records of the sessions, their terminals, and where I sit.
    pub fn new(context: C) -> Self {
        Client {
            context,
            places: RwLock::default(),
        }
    }

    /// Access the underlying context.
    pub fn context(&self) -> &C {
        &self.context
    }

    /// Access the PTY backend, if available.
    pub fn pty(&self) -> Option<&C::Pty> {
        self.context.pty()
    }

    /// Access the client configuration.
    pub fn config(&self) -> &Config {
        self.context.config()
    }

    /// Access the git backend, if available.
    pub fn git(&self) -> Result<&C::Git, GitUnavailable> {
        self.context.git()
    }

    /// Start a new session.
    ///
    /// 1. **Owner** — When `opts.owner` names a session whose directory is
    ///    there, that session is returned, and nothing is made.
    /// 2. **Branch and worktree** — Derives a branch name from the `prompt`
    ///    (or uses `opts.branch`) and creates its worktree. Git's part, which
    ///    goes with the old factory in step D6.
    /// 3. **Session** — The sessions keep it, start its terminal, named after
    ///    the worktree (with a number when that name is taken), and switch the
    ///    client to it when `opts.switch` asks.
    pub async fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> std::result::Result<StartSessionOutput, StartSessionError> {
        start::start_session(&self.context, prompt, opts).await
    }

    /// The second step of [`start_session`](Self::start_session) alone, which takes as long as the disk does: no
    /// session starts, and none is read.
    pub fn make_worktree(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> std::result::Result<MadeWorktree, StartSessionError> {
        start::make_worktree(&self.context, prompt, opts)
    }

    /// The third step of [`start_session`](Self::start_session) alone, in the worktree that
    /// [`make_worktree`](Self::make_worktree) made.
    pub async fn start_in_worktree(
        &self,
        made: MadeWorktree,
        asked_by: AskedBy,
    ) -> std::result::Result<StartSessionOutput, StartSessionError> {
        start::start_in_worktree(&self.context, made, asked_by).await
    }

    /// Takes whose each directory is, whole: the workspaces of this machine, and the worktrees in them that are none
    /// of theirs. Each session that is in a workspace by its directory alone keeps that as its place, also for a
    /// process that nobody states anything to.
    pub async fn state_places(
        &self,
        places: std::collections::BTreeMap<PathBuf, komrade_session::Place>,
    ) -> std::result::Result<(), KeepPlacesError> {
        let places = handed::resolved(places);
        *self.places.write().unwrap_or_else(PoisonError::into_inner) = places.clone();
        handed::keep_places(&self.context, places).await
    }

    /// Tries again to keep the place of each session that is in one by its directory alone, as it was stated last.
    pub async fn keep_places(&self) -> std::result::Result<(), KeepPlacesError> {
        handed::keep_places(&self.context, self.places()).await
    }

    /// Takes that `directory` is `workspace` from now on, next to what was stated before, and keeps that as the place
    /// of the sessions there. It fails when one of those did not keep it, and not for another one.
    pub async fn enroll(
        &self,
        workspace: komrade_session::WorkspaceAddress,
        directory: &Path,
    ) -> std::result::Result<(), KeepPlacesError> {
        let place = komrade_session::Place::Workspace { workspace };
        let stated = handed::resolved(Places::from([(directory.into(), place.clone())]));
        let places = {
            let mut places = self.places.write().unwrap_or_else(PoisonError::into_inner);
            places.extend(stated);
            places.clone()
        };
        match handed::keep_places(&self.context, places).await {
            Err(KeepPlacesError::Refused {
                error: komrade_session::KeepPlacesError::NotSaved { sessions },
            }) if sessions.iter().all(|it| it.session.place != place) => Ok(()),
            kept => kept,
        }
    }

    fn places(&self) -> Places {
        self.places
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// End every session of the workspace of `opts`, and what runs in them. The first that does not end stops it, and
    /// none ends while another session is in one of the directories that go next. This removes none of them, and a
    /// terminal that I started there by hand goes on.
    ///
    /// `places` says whose each directory of the workspace is now, and counts over what was stated before. Once
    /// `is_awaited` says that nobody waits any more, no further session is ended.
    ///
    /// None ends while one of them `is_held_back`, which is asked of every session of the machine right before the first
    /// ends.
    pub async fn end_all_of(
        &self,
        places: std::collections::BTreeMap<PathBuf, komrade_session::Place>,
        opts: EndAllOpts,
        is_held_back: impl Fn(&komrade_session::SessionId) -> bool + Send + Sync,
        is_awaited: impl Fn() -> bool + Send + Sync,
    ) -> std::result::Result<Vec<Session>, EndAllError> {
        let mut known = self.places();
        known.extend(handed::resolved(places));
        let opts = EndAllOpts {
            going: handed::resolved_too(opts.going),
            ..opts
        };
        handed::end_all_of(&self.context, known, opts, is_held_back, is_awaited).await
    }

    /// The same as [`sessions_now`](Self::sessions_now), where `places` counts over what was stated before, as it does
    /// for [`end_all_of`](Self::end_all_of).
    pub async fn sessions_in_places(
        &self,
        places: std::collections::BTreeMap<PathBuf, komrade_session::Place>,
    ) -> std::result::Result<komrade_session::Sessions, komrade_session::SessionStoreError> {
        let mut known = self.places();
        known.extend(handed::resolved(places));
        handed::sessions_now(&self.context, known).await
    }

    /// The sessions of this machine as they are now, with what tmux and the disk say of them: what is kept is read
    /// again, so what another process did is in it.
    pub async fn sessions_now(
        &self,
    ) -> std::result::Result<komrade_session::Sessions, komrade_session::SessionStoreError> {
        handed::sessions_now(&self.context, self.places()).await
    }

    /// The session `id` as it is kept, with its address when it is in a workspace, or `None` when no such session is.
    /// Neither tmux nor the disk of another session is asked, so nobody waits for one.
    pub async fn session_kept(
        &self,
        id: &komrade_session::SessionId,
    ) -> std::result::Result<Option<KeptSession>, komrade_session::SessionStoreError> {
        handed::session_kept(&self.context, self.places(), id).await
    }

    /// How the terminal of the session `id` stands, or `None` when no such session is kept. No disk is asked, so nothing
    /// is said of its directory.
    pub async fn terminal_of(
        &self,
        id: &komrade_session::SessionId,
    ) -> std::result::Result<
        Option<komrade_session::TerminalState>,
        komrade_session::SessionStoreError,
    > {
        handed::terminal_of(&self.context, id).await
    }

    /// Tell whoever hears what happens to a session that its agent does something else now. Of a session that is not kept
    /// any more nothing is told: it ended, and with it its agent.
    pub async fn tell_status_change(
        &self,
        id: &komrade_session::SessionId,
        change: AgentStatusChange,
    ) -> std::result::Result<(), komrade_session::SessionStoreError> {
        if let Some(KeptSession { session, address }) = self.session_kept(id).await? {
            self.context.tell(SessionsEvent::SessionStatusChanged {
                session,
                address,
                change,
            });
        }
        Ok(())
    }

    /// What the sessions that are kept are called now, and which is the main one of each workspace. Neither tmux nor a disk is asked.
    pub async fn addresses_kept(
        &self,
    ) -> std::result::Result<komrade_session::SessionAddresses, komrade_session::SessionStoreError>
    {
        handed::addresses_kept(&self.context, self.places()).await
    }

    /// Start a session in a directory that is there, with my shell in it. No worktree is made, and nothing shows it.
    pub async fn start_in_directory(
        &self,
        opts: StartInDirectoryOpts,
    ) -> std::result::Result<ChangedSession, StartInDirectoryError> {
        handed::start(&self.context, self.places(), opts).await
    }

    /// Give a session another name in its place, and its terminal the name that follows, also while it runs.
    pub async fn rename_session(
        &self,
        id: komrade_session::SessionId,
        name: komrade_session::SessionName,
    ) -> std::result::Result<ChangedSession, RenameSessionError> {
        handed::rename(&self.context, self.places(), id, name).await
    }

    /// Name a session the main one of its workspace.
    pub async fn set_main_session(
        &self,
        id: komrade_session::SessionId,
    ) -> std::result::Result<ChangedSession, SetMainSessionError> {
        handed::set_main(&self.context, self.places(), id).await
    }

    /// End a session and what runs in it. Its directory stays, also when it is a worktree that was made for it:
    /// [`remove_session`](Self::remove_session) removes that one too. When `caller` is in it, its clients go to the
    /// lobby first.
    pub async fn end_session(
        &self,
        id: komrade_session::SessionId,
        caller: Caller,
        asked_by: AskedBy,
    ) -> std::result::Result<Session, EndSessionError> {
        handed::end(&self.context, id, caller, asked_by).await
    }

    /// Start the terminal of the session `id` again when it is down. Nothing shows it.
    pub async fn start_terminal(
        &self,
        id: komrade_session::SessionId,
    ) -> std::result::Result<RunningSession, OpenSessionError> {
        terminal::start_terminal(&self.context, self.places(), id).await
    }

    /// Show the session `id`, starting its terminal again first when it is down.
    pub async fn show_session(
        &self,
        id: komrade_session::SessionId,
        show_in: ShowIn,
    ) -> std::result::Result<RunningSession, OpenSessionError> {
        terminal::show_session(&self.context, self.places(), id, show_in).await
    }

    /// Show the terminal that is called `name`, whoever started it.
    pub async fn show_terminal(
        &self,
        name: komrade_session::TerminalName,
        show_in: ShowIn,
    ) -> std::result::Result<(), OpenTerminalError> {
        terminal::show_terminal(&self.context, name, show_in).await
    }

    /// My shell in `directory` that is no session, started when there is none. Nothing shows it.
    pub async fn start_shell(
        &self,
        directory: PathBuf,
    ) -> std::result::Result<komrade_session::OpenedShell, OpenShellError> {
        terminal::start_shell(&self.context, directory).await
    }

    /// End the shells that komrade started in `directory`, which is gone, and that are no session. One that I started
    /// there by hand goes on.
    pub async fn end_shells(&self, directory: PathBuf) -> std::result::Result<(), EndShellsError> {
        terminal::end_shells(&self.context, directory).await
    }

    /// Show my shell in `directory` that is no session, starting one first when there is none.
    pub async fn show_shell(
        &self,
        directory: PathBuf,
        show_in: ShowIn,
    ) -> std::result::Result<komrade_session::OpenedShell, OpenShellError> {
        terminal::show_shell(&self.context, directory, show_in).await
    }

    /// What is on the screen of the terminal that is called `name`, whoever started it.
    pub async fn read_terminal(
        &self,
        name: &komrade_session::TerminalName,
    ) -> std::result::Result<String, komrade_session::ReadTerminalError> {
        terminal::read_terminal(&self.context, name).await
    }

    /// Attach to the terminal that is called `name` as a stream of bytes, drawn at `size`, whoever started it. It is not
    /// started when it is down. Dropping what this returns detaches, and ends nothing.
    pub async fn attach_terminal(
        &self,
        name: &komrade_session::TerminalName,
        size: komrade_session::TerminalSize,
        sizing: komrade_session::Sizing,
    ) -> std::result::Result<AttachedPty, komrade_session::AttachTerminalError> {
        terminal::attach_terminal(&self.context, name, size, sizing).await
    }

    /// The terminal that is called `name` now, to type in. My keys do not reach it before that, and
    /// its status line says `why`.
    pub fn hold_terminal(
        &self,
        name: &komrade_session::TerminalName,
        why: &str,
    ) -> std::result::Result<HeldTerminal<<C::Pty as komrade_pty::PtyBackend>::Pty>, TypeLineError>
    {
        terminal::hold_terminal(&self.context, name, why)
    }

    /// Shows `lines` next to the terminal of the session `id`, whatever that is called now, to everybody who looks at it.
    pub async fn announce_in(
        &self,
        id: &komrade_session::SessionId,
        lines: &[String],
    ) -> std::result::Result<(), AnnounceError> {
        terminal::announce_in(&self.context, self.places(), id, lines).await
    }

    /// List the sessions, the newest first, with their status checks.
    pub async fn list_sessions(
        &self,
        opts: ListSessionsOpts,
    ) -> std::result::Result<Vec<SessionEntry>, ListSessionsError> {
        list::list_sessions(&self.context, opts).await
    }

    /// Open the one session that `query` matches (its ID or the start of it,
    /// its directory, its branch, or words of its prompt; see
    /// [`SessionMatch`]), starting its terminal again when it is down, and
    /// switch the client to it or attach this terminal, per
    /// [`OpenSessionOpts::mode`].
    pub async fn open_session(
        &self,
        query: &str,
        opts: OpenSessionOpts,
    ) -> std::result::Result<OpenSessionOutput, OpenSessionError> {
        open::open_session(&self.context, self.places(), query, opts).await
    }

    /// The session started with `owner` (see [`StartSessionOpts::owner`])
    /// whose directory is there, if any.
    pub async fn find_session_by_owner(
        &self,
        owner: &komrade_session::Owner,
    ) -> std::result::Result<Option<Session>, StartSessionError> {
        start::find_by_owner(&self.context, owner).await
    }

    /// The windows of `session`, each running or finished; empty if its tmux
    /// session is gone.
    pub fn session_windows(
        &self,
        session: &Session,
    ) -> std::result::Result<Vec<komrade_pty::PtyWindow>, SessionWindowError> {
        windows::windows(&self.context, session)
    }

    /// Run `cmd` in a new window called `window` of `session`, in its worktree.
    /// The window keeps its output and exit status after the command ends.
    pub fn run_in_session(
        &self,
        session: &Session,
        window: &str,
        cmd: &str,
    ) -> std::result::Result<(), SessionWindowError> {
        windows::run(&self.context, session, window, cmd)
    }

    /// Kill the window called `window` of `session`.
    pub fn kill_session_window(
        &self,
        session: &Session,
        window: &str,
    ) -> std::result::Result<(), SessionWindowError> {
        windows::kill(&self.context, session, window)
    }

    /// Rename the window called `window` of `session` to `to`.
    pub fn rename_session_window(
        &self,
        session: &Session,
        window: &str,
        to: &str,
    ) -> std::result::Result<(), SessionWindowError> {
        windows::rename(&self.context, session, window, to)
    }

    /// Keep with the session `id` which conversation its agent was in last.
    pub async fn keep_conversation(
        &self,
        id: SessionId,
        conversation: komrade_session::Conversation,
    ) -> std::result::Result<(), KeepConversationError> {
        conversation::keep(&self.context, id, conversation).await
    }

    /// Orphan `session`: clear its owner, so it lives on as a plain session
    /// that its former owner no longer manages. It keeps running.
    pub async fn orphan_session(
        &self,
        session: &Session,
    ) -> std::result::Result<Session, OrphanSessionError> {
        orphan::orphan(&self.context, session).await
    }

    /// Forget those of `seen` whose directory is gone still, and end their terminals.
    pub async fn forget_gone(
        &self,
        seen: &[SessionId],
        asked_by: AskedBy,
    ) -> std::result::Result<Vec<Session>, PruneSessionsError> {
        prune::forget_gone(&self.context, seen, asked_by).await
    }

    /// Remove the one session that `query` matches (as
    /// [`open_session`](Self::open_session) matches):
    ///
    /// 1. **Safety checks** — Unless `opts.force`, refuses when its worktree has
    ///    uncommitted changes or unpushed commits.
    /// 2. **Worktree** — Removes it. Skipped when its directory is gone, and for a session that was handed its
    ///    directory, or whose worktree was adopted as a workspace: that stays and is not checked.
    /// 3. **Session** — Its terminal ends, once the caller is sent to the lobby when
    ///    they are in it, and the sessions forget it last.
    pub async fn remove_session(
        &self,
        query: &str,
        opts: RemoveSessionOpts,
    ) -> std::result::Result<RemoveSessionOutput, RemoveSessionError> {
        remove::remove_session(&self.context, self.places(), query, opts).await
    }
}
