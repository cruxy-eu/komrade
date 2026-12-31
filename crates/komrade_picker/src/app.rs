use crate::key::Key;
use crate::picker::RunsIn;
use crate::rows::{
    Directory, Group, Here, Listing, PickerBuildDir, PickerData, PickerPullRequest,
    PickerPullRequestState, PickerSession, PickerTmuxSession, PickerWorktree, PickerWorktreeKind,
    Row, Rows, dir_name, owns_worktree,
};
use crate::search::Query;
use komrade_review_api::{BranchToCheck, CheckedBranch, CheckedPullRequest, ForgeError};
use komrade_sessions_api::{Place, Session, SessionId, Terminal};
use komrade_workspaces_api::Cleaned;
use std::cell::Cell;
use std::path::{Path, PathBuf};

/// What the user picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Open(Box<Session>),
    /// Open my shell in the worktree at this path, which has no session.
    OpenWorktree(PathBuf),
    /// Open the tmux session of this name, which is no session of komrade's.
    OpenTmux(String),
    /// Start a session described by `prompt`, in a worktree next to the one at `cwd`.
    Create {
        cwd: PathBuf,
        prompt: String,
    },
    Quit,
    /// There was nothing to pick from: no daemon answers, for this reason.
    NoDaemon {
        reason: String,
    },
    /// A shell instead of the lobby.
    Shell,
}

/// Something the picker does without closing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    /// Delete the build directories of the worktree at `worktree`.
    Clean {
        worktree: PathBuf,
        /// The worktree's directory name, for messages.
        name: String,
        /// What will be deleted, when it has been measured.
        build_dirs: Option<Vec<PickerBuildDir>>,
    },
    /// Remove a session: its tmux session, its entry, and the worktree that
    /// was made for it. One of a workspace, or that it was handed, stays.
    /// Forced, uncommitted changes and unpushed commits go with it.
    DeleteSession {
        session: Session,
        directory: Directory,
        force: bool,
    },
    /// Remove a worktree that has no session, and its tmux session.
    /// Forced, uncommitted changes and unpushed commits go with it.
    DeleteWorktree {
        worktree: PickerWorktree,
        force: bool,
    },
    /// Remove a repository's own clone, the whole directory with its `.git`,
    /// and its tmux session. Always forced, and asked for by its name.
    DeleteClone { clone: PickerWorktree },
}

impl Action {
    /// The directory name of what the action works on, for messages.
    pub(crate) fn name(&self) -> &str {
        match self {
            Action::Clean { name, .. } => name,
            Action::DeleteSession { session, .. } => dir_name(&session.directory),
            Action::DeleteWorktree { worktree, .. } => worktree.dir_name(),
            Action::DeleteClone { clone } => clone.dir_name(),
        }
    }

    /// Whether the action runs only once the name of what it works on is
    /// typed, never with a yes, nor for several rows at once.
    pub(crate) fn asks_for_its_name(&self) -> bool {
        matches!(self, Action::DeleteClone { .. })
    }

    /// Whether a worktree goes with it.
    pub(crate) fn takes_worktree(&self) -> bool {
        match self {
            Action::Clean { .. } => false,
            Action::DeleteSession {
                session, directory, ..
            } => *directory == Directory::Present && owns_worktree(session),
            Action::DeleteWorktree { .. } | Action::DeleteClone { .. } => true,
        }
    }

    /// The row that it is about.
    fn row(&self) -> RowKey {
        match self {
            Action::Clean { worktree, .. } => RowKey::Worktree(worktree.clone()),
            Action::DeleteSession { session, .. } => RowKey::Session(session.id.clone()),
            Action::DeleteWorktree { worktree, .. } | Action::DeleteClone { clone: worktree } => {
                RowKey::Worktree(worktree.path.clone())
            }
        }
    }

    /// The directory that it works on.
    pub(crate) fn directory(&self) -> &Path {
        match self {
            Action::Clean { worktree, .. } => worktree,
            Action::DeleteSession { session, .. } => &session.directory,
            Action::DeleteWorktree { worktree, .. } | Action::DeleteClone { clone: worktree } => {
                &worktree.path
            }
        }
    }

    fn doing(&self) -> &'static str {
        match self {
            Action::Clean { .. } => "cleaning",
            Action::DeleteSession { force: true, .. }
            | Action::DeleteWorktree { force: true, .. }
            | Action::DeleteClone { .. } => "force deleting",
            Action::DeleteSession { .. } | Action::DeleteWorktree { .. } => "deleting",
        }
    }

    /// What saying yes does, in a word.
    pub(crate) fn verb(&self) -> &'static str {
        match self {
            Action::DeleteSession { force: true, .. }
            | Action::DeleteWorktree { force: true, .. }
            | Action::DeleteClone { .. } => "force delete",
            Action::Clean { .. } | Action::DeleteSession { .. } | Action::DeleteWorktree { .. } => {
                "delete"
            }
        }
    }
}

/// How an action ended well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Done {
    /// Build directories were deleted.
    Freed(Cleaned),
    Deleted,
    /// It is deleted, and this is left of it.
    DeletedAllBut {
        left: String,
    },
}

/// The rows that `M` marked and that I agreed to delete. A forge is asked once more whether each was merged, because a
/// pull request may be opened after the daemon last heard of its branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToCheck {
    /// Each with its branch, when the daemon knows it.
    actions: Vec<(Action, Option<BranchToCheck>)>,
}

impl ToCheck {
    /// What it is about, for messages.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.actions.iter().map(|(action, _)| action.name())
    }

    /// The branches to ask about, each once.
    pub(crate) fn branches(&self) -> Vec<BranchToCheck> {
        let mut branches: Vec<BranchToCheck> = Vec::new();
        for branch in self
            .actions
            .iter()
            .filter_map(|(_, branch)| branch.as_ref())
        {
            if !branches.contains(branch) {
                branches.push(branch.clone());
            }
        }
        branches
    }
}

/// The deletions for which no forge said whether the branch is still merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotChecked {
    pub(crate) actions: Vec<Action>,
    /// Why it is not known.
    pub(crate) reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mode {
    Normal,
    Search,
    Create {
        place: NewSessionPlace,
        input: String,
        /// Whether esc quits the picker instead of closing the dialog:
        /// when the picker was opened for the dialog.
        quit_on_esc: bool,
        /// The session that was made for this text, and did not open.
        made: Option<Session>,
    },
    /// Asking before `Action` runs.
    Confirm(Action),
    /// Asking before the actions on every marked row run.
    ConfirmAll(Vec<Action>),
    /// Asking before rows go of which no forge says that they are merged.
    ConfirmNotChecked(NotChecked),
    /// Asking for the name of what `action` works on, `typed` so far,
    /// before it runs.
    ConfirmByName {
        action: Action,
        typed: String,
    },
}

impl Mode {
    /// Whether keys go to something that I opened or am asked, and not to the list: then none of them closes the
    /// picker or opens a shell because of what the daemon says or does not say.
    pub(crate) fn takes_the_keys(&self) -> bool {
        match self {
            Mode::Normal => false,
            Mode::Search
            | Mode::Create { .. }
            | Mode::Confirm(_)
            | Mode::ConfirmAll(_)
            | Mode::ConfirmNotChecked(_)
            | Mode::ConfirmByName { .. } => true,
        }
    }
}

/// Where a new session goes. It belongs to the dialog: what is listed may change under it, and what is typed then still
/// goes into the dialog, to the place that it was opened for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NewSessionPlace {
    /// What the dialog was opened for, until everything is listed: its project may turn out to be another one.
    /// `None` without `from` is a row that is in no project, such as a tmux session.
    opened_for: Option<OpenedFor>,
    /// What its group is called.
    pub(crate) label: String,
    /// The worktree next to which the session gets its own.
    from: Option<PathBuf>,
    chosen_by: ChosenBy,
    pub(crate) standing: Standing,
}

/// Who said in which project the session starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChosenBy {
    /// I did, by the row, the directory or the worktree that I was in, or by agreeing to what the picker proposed.
    Me,
    /// Nothing was listed that I could choose, so it is the first project.
    Picker,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OpenedFor {
    Directory(PathBuf),
    /// Nothing was listed to start from: the first project that a session can start in, once everything is listed.
    FirstProject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// A session can start there.
    There,
    /// A session can start there, and I did not choose it: enter names it first.
    Proposed,
    /// It is not listed yet, and may be there.
    LookedFor,
    /// The worktree that was there is gone.
    Gone,
    /// The directory is in no project and next to no worktree.
    InNone,
}

/// Why a row gets no action.
enum Refusal {
    /// The action means nothing for this kind of row.
    NotApplicable,
    /// Something is in the way, said as an error.
    Status(String),
    /// There is nothing to do, said as a remark.
    Notice(String),
    /// The row is a worktree of the workspace of this name, which stays.
    Workspace(String),
}

/// What a row stands for, to find it again after the data changed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RowKey {
    Group(PathBuf),
    Session(SessionId),
    Worktree(PathBuf),
    Tmux(String),
}

/// The row that the cursor is on, as it is found again.
#[derive(Debug, Clone)]
struct Selected {
    key: RowKey,
    /// Whether it is the one among what was opened last.
    is_recent: bool,
    /// Where a session that is started from it goes. `None` for a row that none is started from.
    directory: Option<PathBuf>,
}

/// Said to a key that would work on the row of the cursor.
const STILL_LOOKED_FOR: &str = "the row you were on is still looked for";

#[derive(Debug)]
pub(crate) struct App {
    pub(crate) sessions: Vec<PickerSession>,
    pub(crate) worktrees: Vec<PickerWorktree>,
    pub(crate) tmux_sessions: Vec<PickerTmuxSession>,
    /// How many of what was opened last are listed on top.
    recent_count: usize,
    /// What the pane of a tmux session shows, by the session's name.
    pub(crate) preview: Option<(String, String)>,
    pub(crate) rows: Rows,
    pub(crate) visible: Vec<usize>,
    pub(crate) cursor: usize,
    /// The row that the cursor was on, while it is not listed and may come back: until then no row is selected.
    awaited: Option<Selected>,
    was_current_listed: bool,
    /// The first row the list showed when it was last drawn, so the list
    /// only scrolls when the cursor leaves what is on screen.
    pub(crate) list_offset: Cell<usize>,
    /// The rows marked with space or `M`; `x`, `d` and `D` work on all of
    /// them.
    marked: Vec<RowKey>,
    /// Those of them that `M` marked.
    marked_as_merged: Vec<RowKey>,
    pub(crate) mode: Mode,
    pub(crate) query: String,
    pub(crate) status: Option<String>,
    /// What an action is doing or did.
    pub(crate) notice: Option<String>,
    /// Confirmed actions the picker has yet to start.
    actions: Vec<Action>,
    /// Confirmed actions that a forge is to be asked about first.
    checks: Vec<ToCheck>,
    /// Those that wait for me to say what to do, one question after another.
    not_checked: Vec<NotChecked>,
    /// Whether the first read has arrived.
    pub(crate) loaded: bool,
    pub(crate) listing: Listing,
    /// Every tmux session that is no session of komrade's.
    pub(crate) terminals: Vec<Terminal>,
    /// Whether I pressed a key in the list, so that the cursor is where I left it.
    is_used: bool,
    pub(crate) runs_in: RunsIn,
    pub(crate) here: Here,
}

impl App {
    /// An empty picker, waiting for its first read. It lists up to
    /// `recent_count` of what was opened last on top.
    pub(crate) fn new(here: Here, recent_count: usize) -> Self {
        Self {
            sessions: Vec::new(),
            worktrees: Vec::new(),
            tmux_sessions: Vec::new(),
            recent_count,
            preview: None,
            rows: Rows::build(&[], &[], &[], &[], &[], 0, &here),
            visible: Vec::new(),
            cursor: 0,
            awaited: None,
            was_current_listed: false,
            list_offset: Cell::new(0),
            marked: Vec::new(),
            marked_as_merged: Vec::new(),
            mode: Mode::Normal,
            query: String::new(),
            status: None,
            notice: None,
            actions: Vec::new(),
            checks: Vec::new(),
            not_checked: Vec::new(),
            loaded: false,
            listing: Listing::First,
            terminals: Vec::new(),
            is_used: false,
            runs_in: RunsIn::Command,
            here,
        }
    }

    /// Open the dialog starting a session in the group of `dir`, which may
    /// not be listed yet. What is typed meanwhile goes into it.
    pub(crate) fn new_session_in(mut self, dir: PathBuf) -> Self {
        self.mode = Mode::Create {
            place: self.place_for(Some(OpenedFor::Directory(dir))),
            input: String::new(),
            quit_on_esc: true,
            made: None,
        };
        self
    }

    /// The picker is there again after what I chose failed, for this
    /// reason.
    pub(crate) fn failed(&mut self, reason: String) {
        self.notice = None;
        self.status = Some(reason);
    }

    /// The session of the open dialog was made, and did not open for this
    /// reason: enter opens it, and makes no other one for the same text.
    pub(crate) fn made(&mut self, session: Session, reason: String) {
        if let Mode::Create { made, .. } = &mut self.mode {
            *made = Some(session);
        }
        self.failed(reason);
    }

    /// Show `data`, keeping the selection, the marks, the search and an open
    /// dialog where what they point at is still there, or may come back.
    pub(crate) fn set_data(&mut self, data: PickerData) {
        let selected = self.awaited.take().or_else(|| {
            let row = self.selected_row()?;
            Some(self.selected_as(row))
        });

        self.sessions = data.sessions;
        self.worktrees = data.worktrees;
        self.tmux_sessions = data.tmux_sessions;
        self.terminals = data.terminals;
        self.listing = data.listing;
        let is_whole = self.listing == Listing::Whole;
        let current = self.here.current_worktree.as_deref();
        if current.is_some_and(|path| self.is_listed(path)) {
            self.was_current_listed = true;
            self.here.is_current_gone = false;
        } else if is_whole {
            self.here.is_current_gone = self.was_current_listed;
        }
        self.rows = Rows::build(
            &self.sessions,
            &self.worktrees,
            &data.projects,
            &self.tmux_sessions,
            &data.recent,
            self.recent_count,
            &self.here,
        );
        self.refilter();
        if is_whole {
            let keys = self.listed_keys();
            self.marked.retain(|key| keys.contains(key));
            self.marked_as_merged.retain(|key| keys.contains(key));
        }

        let found = selected.as_ref().and_then(|selected| {
            self.visible.iter().position(|&index| {
                let row = self.rows.rows[index];
                self.is_recent(row) == selected.is_recent && self.key_of(row) == selected.key
            })
        });
        let was_on_work = matches!(
            selected.as_ref().map(|selected| &selected.key),
            Some(RowKey::Session(_) | RowKey::Worktree(_))
        );
        let is_on_work = found.is_some_and(|cursor| {
            let row = self.rows.rows[self.visible[cursor]];
            matches!(row, Row::Session { .. } | Row::Worktree { .. })
        });
        match found {
            Some(cursor) if self.is_used || is_on_work => self.cursor = cursor,
            None if !is_whole && (self.is_used || was_on_work) => self.awaited = selected,
            // Worktrees come in after the first read too.
            _ if !self.is_used => {
                self.cursor = self
                    .visible
                    .iter()
                    .position(|&index| !matches!(self.rows.rows[index], Row::Group(_)))
                    .unwrap_or(0);
            }
            _ => {}
        }

        if let Mode::Create { place, .. } = &self.mode {
            let place = self.placed(place.clone());
            if let Mode::Create { place: held, .. } = &mut self.mode {
                *held = place;
            }
        }
        self.loaded = true;
    }

    /// Where a session for `opened_for` goes, which may not be listed yet. The worktree that the picker was opened in
    /// is known before anything is listed.
    fn place_for(&self, opened_for: Option<OpenedFor>) -> NewSessionPlace {
        let label = match &opened_for {
            Some(OpenedFor::Directory(dir)) => self.here.tilde_path(dir),
            Some(OpenedFor::FirstProject) | None => "a project".to_string(),
        };
        let chosen_by = match &opened_for {
            Some(OpenedFor::FirstProject) => ChosenBy::Picker,
            Some(OpenedFor::Directory(_)) | None => ChosenBy::Me,
        };
        self.placed(NewSessionPlace {
            label,
            opened_for,
            from: None,
            chosen_by,
            standing: Standing::LookedFor,
        })
    }

    /// `place` as what is listed now says it is.
    fn placed(&self, mut place: NewSessionPlace) -> NewSessionPlace {
        let is_whole = self.listing == Listing::Whole;
        match &place.opened_for {
            Some(OpenedFor::Directory(dir)) => {
                let is_known =
                    self.here.current_worktree.as_ref() == Some(dir) || self.is_listed(dir);
                // The directory above may be that of another project, as long as its own may still come in.
                let around = || (is_whole || is_known).then(|| self.rows.group_of(dir));
                let group = self.rows.group_at(dir).or_else(|| around().flatten());
                let from = group.and_then(|group| group.create_from.clone());
                place.from = from.or(place.from);
            }
            Some(OpenedFor::FirstProject) if is_whole => {
                let mut groups = self.rows.rows.iter().map(|row| self.home_group(*row));
                place.from = groups.find_map(|group| self.rows.groups[group].create_from.clone());
            }
            Some(OpenedFor::FirstProject) | None => {}
        }
        if is_whole && place.from.is_some() {
            place.opened_for = None;
        }
        if let Some(from) = &place.from
            && is_whole
            && !self.is_there(from)
        {
            // Another worktree of its group does as well.
            let group = self.rows.group_of(from);
            place.from = group
                .and_then(|group| group.create_from.clone())
                .or(place.from);
        }
        place.standing = match &place.from {
            Some(from) if !is_whole || self.is_there(from) => match place.chosen_by {
                ChosenBy::Me => Standing::There,
                ChosenBy::Picker => Standing::Proposed,
            },
            Some(_) => Standing::Gone,
            None if is_whole => Standing::InNone,
            None => Standing::LookedFor,
        };
        let group = place
            .from
            .as_ref()
            .filter(|_| matches!(place.standing, Standing::There | Standing::Proposed));
        if let Some(group) = group.and_then(|from| self.rows.group_of(from)) {
            place.label = group.label.clone();
        }
        place
    }

    /// Whether a session can start next to the worktree at `path`.
    fn is_there(&self, path: &Path) -> bool {
        let is_current = self.here.current_worktree.as_deref() == Some(path);
        is_current && !self.here.is_current_gone || self.is_listed(path)
    }

    /// Whether there is a worktree at `path`, as far as the list says.
    fn is_listed(&self, path: &Path) -> bool {
        let session = |entry: &PickerSession| {
            entry.session.directory == path && entry.directory == Directory::Present
        };
        self.worktree_at(path).is_some() || self.sessions.iter().any(session)
    }

    fn listed_keys(&self) -> Vec<RowKey> {
        self.rows.rows.iter().map(|row| self.key_of(*row)).collect()
    }

    fn selected_as(&self, row: Row) -> Selected {
        let directory = match row {
            Row::Group(group) => self.rows.groups[group].directory(),
            Row::Session { session, .. } => Some(self.sessions[session].session.directory.clone()),
            Row::Worktree { worktree, .. } => Some(self.worktrees[worktree].path.clone()),
            Row::Tmux { .. } => None,
        };
        Selected {
            key: self.key_of(row),
            is_recent: self.is_recent(row),
            directory,
        }
    }

    fn key_of(&self, row: Row) -> RowKey {
        match row {
            Row::Group(group) => RowKey::Group(self.rows.groups[group].path.clone()),
            Row::Session { session, .. } => {
                RowKey::Session(self.sessions[session].session.id.clone())
            }
            Row::Worktree { worktree, .. } => {
                RowKey::Worktree(self.worktrees[worktree].path.clone())
            }
            Row::Tmux { session, .. } => RowKey::Tmux(self.tmux_sessions[session].name.clone()),
        }
    }

    /// Whether `row` is in the group of what was opened last, where it is
    /// listed besides in its own group.
    fn is_recent(&self, row: Row) -> bool {
        self.rows.groups[row.group()].is_recent
    }

    /// The group `row` is in by where it is, also when it is listed with
    /// what was opened last.
    fn home_group(&self, row: Row) -> usize {
        if !self.is_recent(row) {
            return row.group();
        }
        let key = self.key_of(row);
        self.rows
            .rows
            .iter()
            .find(|other| !self.is_recent(**other) && self.key_of(**other) == key)
            .map_or(row.group(), |other| other.group())
    }

    /// What a search looks through for `row`.
    fn search_fields(&self, row: Row) -> Vec<String> {
        let at = |path: &Path| {
            let mut fields = vec![self.here.tilde_path(path)];
            fields.extend(self.rows.names_of(path));
            if let Some(pull_request) = self.pull_request_at(path) {
                fields.push(format!("#{}", pull_request.number));
                fields.push(pull_request.title.clone());
            }
            fields
        };
        match row {
            Row::Group(_) => Vec::new(),
            Row::Session { session, .. } => {
                let session = &self.sessions[session].session;
                let mut fields = at(&session.directory);
                fields.extend(session.branch.clone());
                fields.extend(session.prompt.clone());
                fields.push(session.id.to_string());
                fields
            }
            Row::Worktree { worktree, .. } => {
                let worktree = &self.worktrees[worktree];
                let mut fields = at(&worktree.path);
                fields.extend(worktree.branch.clone());
                fields
            }
            Row::Tmux { session, .. } => {
                let session = &self.tmux_sessions[session];
                let mut fields = vec![session.name.clone()];
                fields.extend(session.windows.iter().map(|window| window.name.clone()));
                fields
            }
        }
    }

    /// What `row` is called in the list.
    pub(crate) fn label_of(&self, row: Row) -> String {
        let group = &self.rows.groups[row.group()];
        match row {
            Row::Group(_) => group.label.clone(),
            Row::Session { session, .. } => {
                self.member_label(group, &self.sessions[session].session.directory)
            }
            Row::Worktree { worktree, .. } => {
                self.member_label(group, &self.worktrees[worktree].path)
            }
            Row::Tmux { session, .. } => self.tmux_sessions[session].name.clone(),
        }
    }

    /// What the worktree at `path` is called in `group`: on its own in
    /// what was opened last, below the group's directory elsewhere.
    fn member_label(&self, group: &Group, path: &Path) -> String {
        if group.is_recent {
            self.rows.path_label(path)
        } else {
            group.member_label(path)
        }
    }

    /// The name of the selected tmux session, the one to preview.
    pub(crate) fn selected_tmux(&self) -> Option<&str> {
        match self.selected_row()? {
            Row::Tmux { session, .. } => Some(&self.tmux_sessions[session].name),
            _ => None,
        }
    }

    /// Show `text` as what the tmux session called `name` shows.
    pub(crate) fn set_preview(&mut self, name: String, text: String) {
        self.preview = Some((name, text));
    }

    /// What to ask the forges before a confirmed action starts, each handed
    /// out once.
    pub(crate) fn take_checks(&mut self) -> Vec<ToCheck> {
        std::mem::take(&mut self.checks)
    }

    /// The confirmed actions, each handed out once.
    pub(crate) fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    /// Show how `action` ended.
    pub(crate) fn finish(&mut self, action: &Action, result: Result<Done, String>) {
        let name = action.name();
        match result {
            Ok(Done::Freed(Cleaned { bytes, kept, .. })) => {
                let mut notice = format!("freed {} in {name}", Self::size(bytes));
                if !kept.is_empty() {
                    let kept: Vec<_> = kept.iter().map(|it| it.to_string_lossy()).collect();
                    let kept = kept.join(", ");
                    notice.push_str(&format!(", kept {kept}: may hold a repository"));
                }
                self.notice = Some(notice);
            }
            Ok(Done::Deleted) => self.notice = Some(format!("deleted {name}")),
            Ok(Done::DeletedAllBut { left }) => {
                self.notice = None;
                self.status = Some(format!("deleted {name}, but {left}"));
            }
            Err(message) => {
                self.notice = None;
                self.status = Some(format!("{} {name} failed: {message}", action.doing()));
            }
        }
    }

    /// Add to the last message that the tmux sessions `terminals` run on in a
    /// directory that is gone: komrade ends none that it did not start.
    pub(crate) fn say_left_running(&mut self, terminals: &[String]) {
        let Some(message) = self.notice.as_mut().or(self.status.as_mut()) else {
            return;
        };
        let runs = match terminals {
            [] => return,
            [terminal] => format!("the tmux session {terminal} runs"),
            terminals => format!("the tmux sessions {} run", terminals.join(", ")),
        };
        message.push_str(&format!("; {runs} on in the directory that is gone"));
    }

    /// Take in what the forges say of the rows of `check` now. Those that are
    /// merged go. One with a newer pull request stays, and one of which
    /// nothing is known is asked about.
    pub(crate) fn checked(&mut self, check: ToCheck, answer: Result<Vec<CheckedBranch>, String>) {
        let mut kept = Vec::new();
        let mut not_checked: Vec<NotChecked> = Vec::new();
        for (action, branch) in check.actions {
            let name = action.name().to_owned();
            match standing(branch.as_ref(), &answer) {
                MergeStanding::Merged => self.actions.push(action),
                MergeStanding::NotMerged(why) => kept.push(format!("{name}: {why}")),
                MergeStanding::NotKnown(reason) => {
                    match not_checked.iter_mut().find(|held| held.reason == reason) {
                        Some(held) => held.actions.push(action),
                        None => not_checked.push(NotChecked {
                            actions: vec![action],
                            reason,
                        }),
                    }
                }
            }
        }
        if !kept.is_empty() {
            self.notice = None;
            self.status = Some(format!("left out {}", kept.join("; ")));
        }
        self.not_checked.extend(not_checked);
        self.ask_next();
    }

    /// Ask about the next rows of which nothing is known, unless I am at
    /// something else.
    fn ask_next(&mut self) {
        if self.mode == Mode::Normal && !self.not_checked.is_empty() {
            self.mode = Mode::ConfirmNotChecked(self.not_checked.remove(0));
        }
    }

    /// `bytes` as a short size, e.g. `1.7 GB`.
    pub(crate) fn size(bytes: u64) -> String {
        const UNITS: [(&str, u64); 3] = [("GB", 1 << 30), ("MB", 1 << 20), ("KB", 1 << 10)];
        for (unit, factor) in UNITS {
            if bytes >= factor {
                return format!("{:.1} {unit}", bytes as f64 / factor as f64);
            }
        }
        format!("{bytes} B")
    }

    /// The pull request of the worktree at `path`, when known.
    pub(crate) fn pull_request_at(&self, path: &Path) -> Option<&PickerPullRequest> {
        self.worktree_at(path)?.pull_request.as_ref()
    }

    /// The build directories of the worktree at `path`, when measured.
    pub(crate) fn build_dirs_at(&self, path: &Path) -> Option<&[PickerBuildDir]> {
        self.worktree_at(path)?.build_dirs.as_deref()
    }

    /// What the build directories of the worktree at `path` take
    /// together, when it has any and they are measured.
    pub(crate) fn build_size_at(&self, path: &Path) -> Option<u64> {
        self.worktree_at(path)?.build_size()
    }

    pub(crate) fn handle_key(&mut self, key: Key) -> Option<Choice> {
        // A key before there is a list, or in the dialog, puts the cursor nowhere.
        self.is_used |= self.loaded && !matches!(self.mode, Mode::Create { .. });
        self.status = None;
        self.notice = None;
        if key == Key::Interrupt {
            return Some(Choice::Quit);
        }
        let choice = match self.mode {
            Mode::Normal => self.handle_normal(key),
            Mode::Search => {
                self.handle_search(key);
                None
            }
            Mode::Create { .. } => self.handle_create(key),
            Mode::Confirm(_) | Mode::ConfirmAll(_) | Mode::ConfirmNotChecked(_) => {
                self.handle_confirm(key);
                None
            }
            Mode::ConfirmByName { .. } => {
                self.handle_confirm_by_name(key);
                None
            }
        };
        self.ask_next();
        choice
    }

    fn handle_normal(&mut self, key: Key) -> Option<Choice> {
        match key {
            Key::Char('j') | Key::Down => self.move_cursor(1),
            Key::Char('k') | Key::Up => self.move_cursor(-1),
            Key::Char('g') => self.move_cursor(isize::MIN),
            Key::Char('G') => self.move_cursor(isize::MAX),
            Key::Char('/') => self.mode = Mode::Search,
            Key::Char('n') | Key::Char('i') => self.open_create(),
            Key::Char(' ' | 'm') if self.awaited.is_some() => self.say_still_looked_for(),
            Key::Char('x' | 'd' | 'D') if self.awaited.is_some() && self.marked.is_empty() => {
                self.say_still_looked_for();
            }
            Key::Char(' ') => self.toggle_mark(),
            Key::Char('M') => self.mark_merged(),
            Key::Char('x') => self.open_action(Self::clean_action),
            Key::Char('d') => self.open_action(Self::delete_action),
            Key::Char('D') => self.open_action(Self::force_delete_action),
            Key::Char('m') => self.say_no_merging(),
            Key::Enter if self.is_awaiting_work() => self.say_still_looked_for(),
            Key::Enter if self.awaited.is_some() => self.open_create(),
            Key::Enter => return self.activate(),
            Key::Esc if !self.marked.is_empty() => self.unmark_all(),
            Key::Char('q') | Key::Esc => return Some(Choice::Quit),
            _ => {}
        }
        None
    }

    fn activate(&mut self) -> Option<Choice> {
        match self.selected_row()? {
            Row::Session { session, .. } => Some(Choice::Open(Box::new(
                self.sessions[session].session.clone(),
            ))),
            Row::Worktree { worktree, .. } => {
                Some(Choice::OpenWorktree(self.worktrees[worktree].path.clone()))
            }
            Row::Tmux { session, .. } => {
                Some(Choice::OpenTmux(self.tmux_sessions[session].name.clone()))
            }
            Row::Group(_) => {
                self.open_create();
                None
            }
        }
    }

    /// Mark the row under the cursor, or unmark it, and move on to the
    /// next. On a group's header, all of the group's rows that are shown:
    /// marked unless every one of them already is.
    fn toggle_mark(&mut self) {
        let Some(row) = self.selected_row() else {
            return;
        };
        let rows: Vec<Row> = match row {
            Row::Group(group) => self
                .visible
                .iter()
                .map(|&index| self.rows.rows[index])
                .filter(|member| !matches!(member, Row::Group(_)) && member.group() == group)
                .collect(),
            row => vec![row],
        };
        let keys: Vec<RowKey> = rows.into_iter().map(|row| self.key_of(row)).collect();
        if keys.iter().all(|key| self.marked.contains(key)) {
            self.marked.retain(|marked| !keys.contains(marked));
            self.marked_as_merged
                .retain(|marked| !keys.contains(marked));
        } else {
            for key in keys {
                if !self.marked.contains(&key) {
                    self.marked.push(key);
                }
            }
        }
        self.move_cursor(1);
    }

    /// Mark every shown session and worktree whose pull request is merged.
    fn mark_merged(&mut self) {
        let keys: Vec<RowKey> = self
            .visible
            .iter()
            .map(|&index| self.rows.rows[index])
            .filter(|&row| {
                self.worktree_of(row).is_ok_and(|(path, _)| {
                    self.pull_request_at(&path).is_some_and(|pull_request| {
                        pull_request.state == PickerPullRequestState::Merged
                    })
                })
            })
            .map(|row| self.key_of(row))
            .collect();
        if keys.is_empty() {
            self.notice = Some("no merged pull requests shown".to_string());
            return;
        }
        for key in keys {
            if !self.marked.contains(&key) {
                self.marked.push(key.clone());
            }
            if !self.marked_as_merged.contains(&key) {
                self.marked_as_merged.push(key);
            }
        }
    }

    fn unmark_all(&mut self) {
        self.marked.clear();
        self.marked_as_merged.clear();
    }

    pub(crate) fn is_marked(&self, row: Row) -> bool {
        !self.marked.is_empty() && self.marked.contains(&self.key_of(row))
    }

    /// How many rows are marked.
    pub(crate) fn marked_count(&self) -> usize {
        self.marked.len()
    }

    /// Ask before running what `action` makes of the marked rows, or of
    /// the row under the cursor when none is marked. Marked rows the action
    /// does not apply to are left out, and so are those it asks the name
    /// of: such a row is acted on alone.
    fn open_action(&mut self, action: fn(&Self, Row) -> Result<Action, Refusal>) {
        if self.marked.is_empty() {
            let Some(row) = self.selected_row() else {
                return;
            };
            match action(self, row) {
                Ok(action) if action.asks_for_its_name() => {
                    self.mode = Mode::ConfirmByName {
                        action,
                        typed: String::new(),
                    };
                }
                Ok(action) => self.mode = Mode::Confirm(action),
                Err(Refusal::Status(status)) => self.status = Some(status),
                Err(Refusal::Notice(notice)) => self.notice = Some(notice),
                Err(Refusal::Workspace(workspace)) => {
                    self.status = Some(format!(
                        "{} is the workspace {workspace}, which `komrade workspace rm` removes",
                        self.label_of(row)
                    ));
                }
                Err(Refusal::NotApplicable) => {}
            }
            return;
        }
        let listed = self.listed_keys();
        let missing = self.marked.iter().filter(|key| !listed.contains(key));
        let missing = missing.count();
        if missing > 0 {
            self.status = Some(format!(
                "{missing} of the marked rows are still looked for; esc unmarks all"
            ));
            return;
        }
        let rows = self.rows.rows.iter();
        let rows = rows.filter(|row| !self.is_recent(**row) && self.is_marked(**row));
        let mut actions = Vec::new();
        let mut by_name = Vec::new();
        let mut workspaces = Vec::new();
        for row in rows {
            match action(self, *row) {
                Ok(action) if action.asks_for_its_name() => {
                    by_name.push(action.name().to_string());
                }
                Ok(action) => actions.push(action),
                Err(Refusal::Workspace(workspace)) => workspaces.push(workspace),
                Err(Refusal::NotApplicable | Refusal::Status(_) | Refusal::Notice(_)) => {}
            }
        }
        let clones = (!by_name.is_empty()).then(|| {
            format!(
                "left out {}: a clone is deleted on its own, by typing its name",
                by_name.join(", ")
            )
        });
        let workspaces = (!workspaces.is_empty()).then(|| {
            format!(
                "left out {}: `komrade workspace rm` removes a workspace",
                workspaces.join(", ")
            )
        });
        let left_out: Vec<String> = clones.into_iter().chain(workspaces).collect();
        let left_out = (!left_out.is_empty()).then(|| left_out.join("; "));
        if actions.is_empty() {
            self.status =
                Some(left_out.unwrap_or_else(|| "nothing to do for the marked rows".to_string()));
        } else {
            self.notice = left_out;
            self.mode = Mode::ConfirmAll(actions);
        }
    }

    /// The path and the directory name of the worktree `row` stands for.
    fn worktree_of(&self, row: Row) -> Result<(PathBuf, String), Refusal> {
        match row {
            Row::Session { session, .. } => {
                let entry = &self.sessions[session];
                Ok((
                    entry.session.directory.clone(),
                    entry.dir_name().to_string(),
                ))
            }
            Row::Worktree { worktree, .. } => {
                let entry = &self.worktrees[worktree];
                Ok((entry.path.clone(), entry.dir_name().to_string()))
            }
            Row::Group(_) | Row::Tmux { .. } => Err(Refusal::NotApplicable),
        }
    }

    fn clean_action(&self, row: Row) -> Result<Action, Refusal> {
        if let Row::Session { session, .. } = row {
            let refused = match self.sessions[session].directory {
                Directory::Present => None,
                Directory::Gone => Some("the worktree is gone"),
                Directory::Unreachable => Some("the worktree cannot be reached"),
            };
            if let Some(refused) = refused {
                return Err(Refusal::Status(refused.to_string()));
            }
        }
        let (worktree, name) = self.worktree_of(row)?;
        let build_dirs = self.build_dirs_at(&worktree).map(<[_]>::to_vec);
        if build_dirs.as_ref().is_some_and(Vec::is_empty) {
            return Err(Refusal::Notice(format!("no build directories in {name}")));
        }
        Ok(Action::Clean {
            worktree,
            name,
            build_dirs,
        })
    }

    fn delete_action(&self, row: Row) -> Result<Action, Refusal> {
        self.deletion(row, false)
    }

    fn force_delete_action(&self, row: Row) -> Result<Action, Refusal> {
        self.deletion(row, true)
    }

    fn deletion(&self, row: Row, force: bool) -> Result<Action, Refusal> {
        match row {
            Row::Session { session, .. } => Ok(Action::DeleteSession {
                session: self.sessions[session].session.clone(),
                directory: self.sessions[session].directory,
                force,
            }),
            Row::Worktree { worktree, .. } => {
                let worktree = &self.worktrees[worktree];
                if let Some(workspace) = &worktree.workspace {
                    return Err(Refusal::Workspace(workspace.to_string()));
                }
                match (worktree.kind, force) {
                    (PickerWorktreeKind::Linked, _) => Ok(Action::DeleteWorktree {
                        worktree: worktree.clone(),
                        force,
                    }),
                    (PickerWorktreeKind::Clone, true) => Ok(Action::DeleteClone {
                        clone: worktree.clone(),
                    }),
                    (PickerWorktreeKind::Clone, false) => Err(Refusal::Status(format!(
                        "{} is a clone, not a worktree; D deletes it once you type its name",
                        worktree.dir_name()
                    ))),
                }
            }
            Row::Group(_) | Row::Tmux { .. } => Err(Refusal::NotApplicable),
        }
    }

    /// Say why nothing is merged: a later version merges again.
    fn say_no_merging(&mut self) {
        if !self.marked.is_empty() {
            self.status = Some("merging is not there for now".to_string());
            return;
        }
        let Some(Ok((worktree, name))) = self.selected_row().map(|row| self.worktree_of(row))
        else {
            return;
        };
        self.status = Some(match self.pull_request_at(&worktree) {
            None => format!("no pull request known for {name}"),
            Some(it) if it.state == PickerPullRequestState::Open && !it.is_draft => {
                format!(
                    "merging is not there for now: merge #{} on its page",
                    it.number
                )
            }
            Some(it) => format!("#{} is {}", it.number, it.state_label()),
        });
    }

    /// Whether a worktree goes with `action` because `M` found it merged.
    fn goes_as_merged(&self, action: &Action) -> bool {
        action.takes_worktree() && self.marked_as_merged.contains(&action.row())
    }

    fn worktree_at(&self, path: &Path) -> Option<&PickerWorktree> {
        self.worktrees.iter().find(|worktree| worktree.path == path)
    }

    fn handle_confirm(&mut self, key: Key) {
        let actions = match &self.mode {
            Mode::Confirm(action) => vec![action.clone()],
            Mode::ConfirmAll(actions) | Mode::ConfirmNotChecked(NotChecked { actions, .. }) => {
                actions.clone()
            }
            _ => return,
        };
        let is_checked = !matches!(self.mode, Mode::ConfirmAll(_));
        // That question comes by itself, while I may be about to type a search or what a new session is for: no letter
        // of that answers it, or goes on to the rows.
        let comes_by_itself = matches!(self.mode, Mode::ConfirmNotChecked(_));
        let is_yes = match key {
            Key::Char('Y') => comes_by_itself,
            Key::Char('y') | Key::Enter => !comes_by_itself,
            _ => false,
        };
        match key {
            _ if is_yes => {
                self.notice = Some(match actions.as_slice() {
                    [action] => format!("{} {}…", action.doing(), action.name()),
                    actions => format!("{} {} rows…", actions[0].doing(), actions.len()),
                });
                let (to_check, sure): (Vec<Action>, Vec<Action>) = actions
                    .into_iter()
                    .partition(|action| !is_checked && self.goes_as_merged(action));
                if !to_check.is_empty() {
                    let actions = to_check
                        .into_iter()
                        .map(|action| {
                            let change = self.worktree_at(action.directory());
                            let change = change.and_then(|worktree| worktree.change.clone());
                            (action, change)
                        })
                        .collect();
                    self.checks.push(ToCheck { actions });
                }
                self.actions.extend(sure);
                if !comes_by_itself {
                    self.unmark_all();
                }
                self.mode = Mode::Normal;
            }
            Key::Char('n') if !comes_by_itself => self.mode = Mode::Normal,
            Key::Esc => self.mode = Mode::Normal,
            _ => {}
        }
    }

    /// Take the name typed to confirm an action: only the exact name of
    /// what it works on runs it, and esc cancels.
    fn handle_confirm_by_name(&mut self, key: Key) {
        let Mode::ConfirmByName { action, typed } = &mut self.mode else {
            return;
        };
        match key {
            Key::Esc => self.mode = Mode::Normal,
            Key::Enter if typed.as_str() == action.name() => {
                let action = action.clone();
                self.notice = Some(format!("{} {}…", action.doing(), action.name()));
                self.actions.push(action);
                self.mode = Mode::Normal;
            }
            Key::Enter => {
                self.status = Some(format!("type {} to {} it", action.name(), action.verb()));
            }
            Key::Backspace => {
                typed.pop();
            }
            Key::Char(c) => typed.push(c),
            _ => {}
        }
    }

    fn say_still_looked_for(&mut self) {
        self.status = Some(STILL_LOOKED_FOR.to_string());
    }

    /// Whether the row that may come back is one that enter opens, and no header.
    fn is_awaiting_work(&self) -> bool {
        self.awaited
            .as_ref()
            .is_some_and(|awaited| !matches!(awaited.key, RowKey::Group(_)))
    }

    /// Opens the dialog, whatever is listed: what is typed next is what the session is for, and no command.
    fn open_create(&mut self) {
        let place = match (&self.awaited, self.selected_row()) {
            (Some(awaited), _) => {
                self.place_for(awaited.directory.clone().map(OpenedFor::Directory))
            }
            (None, Some(row)) => self.place_next_to(row),
            (None, None) => {
                let current = self.here.current_worktree.clone();
                self.place_for(Some(
                    current.map_or(OpenedFor::FirstProject, OpenedFor::Directory),
                ))
            }
        };
        self.mode = Mode::Create {
            place,
            input: String::new(),
            quit_on_esc: false,
            made: None,
        };
    }

    /// Where a session goes that is started from `row`.
    fn place_next_to(&self, row: Row) -> NewSessionPlace {
        let group = &self.rows.groups[self.home_group(row)];
        match &group.create_from {
            Some(from) => NewSessionPlace {
                opened_for: None,
                label: group.label.clone(),
                from: Some(from.clone()),
                chosen_by: ChosenBy::Me,
                standing: Standing::There,
            },
            None => self.place_for(group.directory().map(OpenedFor::Directory)),
        }
    }

    fn handle_search(&mut self, key: Key) {
        match key {
            Key::Esc => {
                self.awaited = None;
                self.query.clear();
                self.mode = Mode::Normal;
                self.refilter();
            }
            Key::Enter => self.mode = Mode::Normal,
            Key::Backspace => {
                self.awaited = None;
                self.query.pop();
                self.refilter();
            }
            Key::Char(c) => {
                self.awaited = None;
                self.query.push(c);
                self.refilter();
            }
            _ => {}
        }
    }

    fn handle_create(&mut self, key: Key) -> Option<Choice> {
        let Mode::Create {
            place,
            input,
            quit_on_esc,
            made,
        } = &mut self.mode
        else {
            return None;
        };
        match key {
            // Without a place for it, what is left is the list.
            Key::Esc if *quit_on_esc && place.standing != Standing::InNone => Some(Choice::Quit),
            Key::Esc => {
                self.mode = Mode::Normal;
                None
            }
            Key::Enter if made.is_some() => made.clone().map(|made| Choice::Open(Box::new(made))),
            Key::Enter => {
                let prompt = input.trim().to_string();
                if prompt.is_empty() {
                    return None;
                }
                let cwd = match place.standing {
                    Standing::There => place.from.clone()?,
                    Standing::Proposed => {
                        place.chosen_by = ChosenBy::Me;
                        place.standing = Standing::There;
                        self.status = Some(format!(
                            "enter again starts it in {}; esc goes to the list, for another project",
                            place.label
                        ));
                        return None;
                    }
                    Standing::LookedFor => {
                        self.status = Some("its worktrees are still looked for".to_string());
                        return None;
                    }
                    Standing::Gone | Standing::InNone => {
                        self.status = Some("there is no place to start it in".to_string());
                        return None;
                    }
                };
                Some(Choice::Create { cwd, prompt })
            }
            Key::Backspace => {
                *made = None;
                input.pop();
                None
            }
            Key::Char(c) => {
                *made = None;
                input.push(c);
                None
            }
            _ => None,
        }
    }

    /// Show the rows every word of the search is found in, and the groups
    /// that have one.
    fn refilter(&mut self) {
        let query = Query::new(&self.query);
        let rows = &self.rows.rows;
        let matched: Vec<bool> = rows
            .iter()
            .map(|row| !matches!(row, Row::Group(_)) && query.matches(&self.search_fields(*row)))
            .collect();
        self.visible = (0..rows.len())
            .filter(|&index| match rows[index] {
                Row::Group(group) => {
                    query.is_empty()
                        || rows
                            .iter()
                            .zip(&matched)
                            .any(|(member, matched)| *matched && member.group() == group)
                }
                _ => matched[index],
            })
            .collect();
        self.cursor = self.cursor.min(self.visible.len().saturating_sub(1));
    }

    fn move_cursor(&mut self, delta: isize) {
        if self.visible.is_empty() {
            return;
        }
        self.awaited = None;
        let last = self.visible.len() as isize - 1;
        self.cursor = (self.cursor as isize).saturating_add(delta).clamp(0, last) as usize;
    }

    /// Where the cursor is, when the row that it was put on is listed.
    pub(crate) fn selected(&self) -> Option<usize> {
        self.awaited.is_none().then_some(self.cursor)
    }

    pub(crate) fn selected_row(&self) -> Option<Row> {
        self.visible
            .get(self.selected()?)
            .map(|&index| self.rows.rows[index])
    }

    #[cfg(test)]
    pub(crate) fn create_target(&self) -> Option<(&str, &Path)> {
        let Mode::Create { place, .. } = &self.mode else {
            return None;
        };
        Some((place.label.as_str(), place.from.as_deref()?))
    }
}

/// How a branch that was merged stands now.
enum MergeStanding {
    Merged,
    /// Its row stays, for this reason.
    NotMerged(String),
    /// No forge says, for this reason.
    NotKnown(String),
}

fn standing(
    branch: Option<&BranchToCheck>,
    answer: &Result<Vec<CheckedBranch>, String>,
) -> MergeStanding {
    let checked = match answer {
        Ok(checked) => checked,
        Err(reason) => return MergeStanding::NotKnown(reason.clone()),
    };
    let found = branch.and_then(|branch| {
        checked
            .iter()
            .find(|it| it.repository == branch.repository && it.branch == branch.branch)
    });
    let Some(found) = found else {
        return MergeStanding::NotKnown("the daemon does not know its branch".to_string());
    };
    match &found.pull_request {
        CheckedPullRequest::Merged { .. } => MergeStanding::Merged,
        CheckedPullRequest::Open { number } => {
            MergeStanding::NotMerged(format!("#{number} is open"))
        }
        CheckedPullRequest::Closed { number } => {
            MergeStanding::NotMerged(format!("#{number} was closed and not merged"))
        }
        CheckedPullRequest::None => {
            MergeStanding::NotMerged("no pull request of its branch is merged".to_string())
        }
        CheckedPullRequest::NoForge => {
            MergeStanding::NotKnown("its repository is on no forge that komrade asks".to_string())
        }
        CheckedPullRequest::NotAnswered { error } => MergeStanding::NotKnown(match error {
            ForgeError::NotSignedIn => "komrade is not signed in to its forge".to_string(),
            ForgeError::ProgramMissing { program } => {
                format!(
                    "the daemon does not find `{program}`, which signs in to its forge: install it"
                )
            }
            ForgeError::SwitchedOff => "asking its forge is switched off".to_string(),
            ForgeError::AskedToWait { until } => {
                format!("its forge asks to wait until {} UTC", until.format("%H:%M"))
            }
            ForgeError::Unreachable { reason } => {
                format!("its forge did not answer: {reason}")
            }
        }),
    }
}

/// The workspace that `session` lives in, which its worktree stays with.
pub(crate) fn workspace_of(session: &Session) -> Option<String> {
    match &session.place {
        Place::Workspace { workspace } => Some(workspace.to_string()),
        Place::Home { .. } | Place::Free => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recent::PickerRecent;
    use crate::rows::PickerProject;
    use komrade_sessions_api::TerminalState;

    fn session(path: &str, branch: &str, prompt: &str, live: bool) -> PickerSession {
        PickerSession::from(Session {
            id: branch.into(),
            place: Place::Free,
            name: branch.to_string(),
            terminal: branch.to_string(),
            state: if live {
                TerminalState::Live
            } else {
                TerminalState::Down
            },
            directory: PathBuf::from(path),
            branch: Some(branch.to_string()),
            prompt: Some(prompt.to_string()),
            started_at: Default::default(),
            agent: None,
            conversation: None,
            role: komrade_sessions_api::SessionRole::Other,
        })
    }

    fn here() -> Here {
        Here {
            current_worktree: Some(PathBuf::from("/repos/alpha/main")),
            is_current_gone: false,
            home: None,
        }
    }

    fn worktree(path: &str) -> PickerWorktree {
        PickerWorktree {
            path: PathBuf::from(path),
            kind: PickerWorktreeKind::Linked,
            branch: Some("main".to_string()),
            workspace: None,
            live: false,
            build_dirs: None,
            pull_request: None,
            change: None,
        }
    }

    fn data() -> PickerData {
        PickerData {
            sessions: vec![
                session("/repos/alpha/feat-login", "feat/login", "login form", true),
                session(
                    "/repos/alpha/fix-crash",
                    "fix/crash",
                    "crash on start",
                    false,
                ),
            ],
            worktrees: vec![worktree("/repos/alpha/main")],
            projects: Vec::new(),
            ..PickerData::default()
        }
    }

    fn app() -> App {
        let mut app = App::new(here(), 5);
        app.set_data(data());
        app
    }

    fn selected_dir(app: &App) -> Option<&str> {
        match app.selected_row()? {
            Row::Session { session, .. } => Some(app.sessions[session].dir_name()),
            Row::Worktree { worktree, .. } => Some(app.worktrees[worktree].dir_name()),
            Row::Tmux { session, .. } => Some(&app.tmux_sessions[session].name),
            Row::Group(_) => None,
        }
    }

    #[test]
    fn starts_on_the_first_entry_and_moves_with_j_and_k() {
        let mut app = app();
        assert_eq!(selected_dir(&app), Some("feat-login"));
        app.handle_key(Key::Char('j'));
        assert_eq!(selected_dir(&app), Some("fix-crash"));
        app.handle_key(Key::Char('j'));
        assert_eq!(selected_dir(&app), Some("main"));
        app.handle_key(Key::Char('j'));
        assert_eq!(selected_dir(&app), Some("main"));
        app.handle_key(Key::Char('g'));
        assert_eq!(app.selected_row(), Some(Row::Group(0)));
    }

    #[test]
    fn enter_opens_the_selected_session_or_worktree() {
        let mut app = app();
        let choice = app.handle_key(Key::Enter);
        assert!(matches!(choice, Some(Choice::Open(s)) if s.id.as_str() == "feat/login"));

        app.handle_key(Key::Char('G'));
        let choice = app.handle_key(Key::Enter);
        assert!(matches!(choice, Some(Choice::OpenWorktree(w)) if dir_name(&w) == "main"));
    }

    #[test]
    fn i_opens_the_dialog_and_enter_creates_next_to_the_current_worktree() {
        let mut app = app();
        app.handle_key(Key::Char('i'));
        assert!(matches!(app.mode, Mode::Create { .. }));
        for c in "add logout".chars() {
            app.handle_key(Key::Char(c));
        }
        let choice = app.handle_key(Key::Enter);
        assert_eq!(
            choice,
            Some(Choice::Create {
                cwd: PathBuf::from("/repos/alpha/main"),
                prompt: "add logout".to_string(),
            })
        );
    }

    #[test]
    fn esc_closes_the_dialog_without_creating() {
        let mut app = app();
        app.handle_key(Key::Char('i'));
        app.handle_key(Key::Char('x'));
        assert_eq!(app.handle_key(Key::Esc), None);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn search_filters_rows_and_esc_clears() {
        let mut app = app();
        app.handle_key(Key::Char('/'));
        app.handle_key(Key::Char('c'));
        app.handle_key(Key::Char('r'));
        assert_eq!(app.visible.len(), 2);
        app.handle_key(Key::Enter);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(selected_dir(&app), Some("fix-crash"));
        app.handle_key(Key::Char('/'));
        app.handle_key(Key::Esc);
        assert_eq!(app.visible.len(), 4);
    }

    fn search(app: &mut App, typed: &str) {
        app.handle_key(Key::Char('/'));
        for c in typed.chars() {
            app.handle_key(Key::Char(c));
        }
        app.handle_key(Key::Enter);
    }

    fn project(path: &str, name: &str, aliases: &[&str]) -> PickerProject {
        PickerProject {
            path: PathBuf::from(path),
            name: name.to_string(),
            aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        }
    }

    fn shown(app: &App) -> Vec<String> {
        app.visible
            .iter()
            .map(|&index| app.label_of(app.rows.rows[index]))
            .collect()
    }

    #[test]
    fn search_words_match_in_any_order_and_in_the_path_above_the_row() {
        let mut app = App::new(Here::default(), 0);
        app.set_data(PickerData {
            worktrees: vec![
                worktree("/work/acme/blog/main"),
                PickerWorktree {
                    branch: Some("feat/search".to_string()),
                    ..worktree("/work/acme/blog/feat-search")
                },
                worktree("/work/acme/other/main"),
            ],
            projects: vec![project("/work/acme", "acme", &[])],
            ..PickerData::default()
        });

        search(&mut app, "blog main");
        assert_eq!(shown(&app), vec!["acme", "blog/main"]);

        app.handle_key(Key::Char('/'));
        app.handle_key(Key::Esc);
        search(&mut app, "MAIN acme/bl");
        assert_eq!(shown(&app), vec!["acme", "blog/main"]);
    }

    #[test]
    fn a_project_is_found_by_its_alias_and_recent_rows_are_named_after_it() {
        let mut app = App::new(Here::default(), 5);
        app.set_data(PickerData {
            worktrees: vec![
                worktree("/work/acme/webshop/main"),
                worktree("/work/acme/blog/main"),
            ],
            projects: vec![project("/work/acme/webshop", "shop", &["store"])],
            recent: vec![PickerRecent::Worktree(PathBuf::from(
                "/work/acme/webshop/main",
            ))],
            ..PickerData::default()
        });
        assert_eq!(shown(&app)[..3], ["recent", "shop/main", "/work/acme/blog"]);

        search(&mut app, "store");
        assert_eq!(shown(&app), vec!["recent", "shop/main", "shop", "main"]);
    }

    #[test]
    fn search_finds_a_row_by_its_prompt_branch_and_pull_request() {
        let mut app = app();
        search(&mut app, "start fix/");
        assert_eq!(shown(&app), vec!["/repos/alpha", "fix-crash"]);

        let mut app = app_with(with_pull_request(
            "/repos/alpha/main",
            PickerPullRequestState::Open,
            false,
        ));
        search(&mut app, "LOGIN #83");
        assert_eq!(shown(&app).len(), 2);
        app.handle_key(Key::Char('/'));
        app.handle_key(Key::Esc);
        search(&mut app, "#91");
        assert_eq!(shown(&app), Vec::<String>::new());
    }

    fn app_with_recent() -> App {
        let mut app = App::new(here(), 5);
        app.set_data(PickerData {
            recent: vec![
                PickerRecent::Worktree(PathBuf::from("/repos/alpha/main")),
                PickerRecent::Worktree(PathBuf::from("/repos/alpha/fix-crash")),
            ],
            ..data()
        });
        app
    }

    #[test]
    fn what_was_opened_last_is_on_top_and_opens_like_its_row_below() {
        let mut app = app_with_recent();
        assert_eq!(
            shown(&app),
            vec![
                "recent",
                "/repos/alpha/main",
                "/repos/alpha/fix-crash",
                "/repos/alpha",
                "feat-login",
                "fix-crash",
                "main"
            ]
        );

        let choice = app.handle_key(Key::Enter);
        assert!(matches!(choice, Some(Choice::OpenWorktree(w)) if dir_name(&w) == "main"));
    }

    #[test]
    fn a_row_marked_on_top_is_acted_on_once_and_n_creates_next_to_it() {
        let mut app = app_with_recent();
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Char('d'));
        assert!(matches!(&app.mode, Mode::ConfirmAll(actions) if actions.len() == 1));
        app.handle_key(Key::Esc);

        app.handle_key(Key::Char('n'));
        assert_eq!(
            app.create_target().map(|(label, _)| label),
            Some("/repos/alpha")
        );
    }

    #[test]
    fn fresh_data_keeps_the_selection_on_the_row_below_not_the_one_on_top() {
        let mut app = app_with_recent();
        app.handle_key(Key::Char('G'));
        let cursor = app.cursor;

        app.set_data(PickerData {
            recent: vec![PickerRecent::Worktree(PathBuf::from("/repos/alpha/main"))],
            ..data()
        });

        assert_eq!(app.cursor, cursor - 1);
        assert_eq!(selected_dir(&app), Some("main"));
    }

    #[test]
    fn a_new_session_opens_the_dialog_in_the_project_of_the_directory_and_esc_quits() {
        let mut app =
            App::new(Here::default(), 5).new_session_in(PathBuf::from("/work/acme/webshop"));
        app.set_data(PickerData {
            worktrees: vec![
                worktree("/work/acme/webshop/main"),
                worktree("/work/acme/blog/main"),
            ],
            projects: vec![project("/work/acme/webshop", "shop", &[])],
            recent: vec![PickerRecent::Worktree(PathBuf::from(
                "/work/acme/blog/main",
            ))],
            ..PickerData::default()
        });

        assert_eq!(
            app.create_target(),
            Some(("shop", Path::new("/work/acme/webshop/main")))
        );
        assert_eq!(app.handle_key(Key::Esc), Some(Choice::Quit));
    }

    #[test]
    fn a_new_session_waits_for_its_project_and_keeps_what_is_typed() {
        let mut app =
            App::new(Here::default(), 5).new_session_in(PathBuf::from("/repos/beta/main"));
        assert_eq!(standing_of(&app), Some(Standing::LookedFor));
        type_text(&mut app, "make it ready");
        app.set_data(data());
        assert_eq!(standing_of(&app), Some(Standing::InNone));
        assert_eq!(app.handle_key(Key::Enter), None);

        let mut later = data();
        later.worktrees.push(worktree("/repos/beta/main"));
        app.set_data(later);
        let created = app.handle_key(Key::Enter);
        assert!(
            matches!(&created, Some(Choice::Create { cwd, prompt }) if cwd == Path::new("/repos/beta/main") && prompt == "make it ready"),
            "{created:?}"
        );

        let mut app =
            App::new(Here::default(), 5).new_session_in(PathBuf::from("/repos/beta/main"));
        app.set_data(data());
        assert_eq!(app.handle_key(Key::Esc), None, "the list is what is left");
        assert_eq!(app.mode, Mode::Normal);
    }

    fn standing_of(app: &App) -> Option<Standing> {
        match &app.mode {
            Mode::Create { place, .. } => Some(place.standing),
            _ => None,
        }
    }

    #[test]
    fn n_opens_the_dialog_like_i() {
        let mut app = app();
        app.handle_key(Key::Char('n'));
        assert!(matches!(app.mode, Mode::Create { .. }));
    }

    #[test]
    fn before_the_first_read_there_is_nothing_to_pick() {
        let mut app = App::new(here(), 5);
        assert!(!app.loaded);
        assert_eq!(app.handle_key(Key::Enter), None);
    }

    #[test]
    fn fresh_data_keeps_the_selection_on_the_same_entry() {
        let mut app = app();
        app.handle_key(Key::Char('j'));
        assert_eq!(selected_dir(&app), Some("fix-crash"));

        let mut fresh = data();
        fresh.sessions.insert(
            0,
            session(
                "/repos/alpha/add-search",
                "feat/search",
                "search box",
                false,
            ),
        );
        fresh.sessions.swap(1, 2);
        app.set_data(fresh);

        assert_eq!(selected_dir(&app), Some("fix-crash"));
    }

    #[test]
    fn fresh_data_without_the_selected_entry_stays_in_place() {
        let mut app = app();
        app.handle_key(Key::Char('j'));
        let cursor = app.cursor;

        let mut fresh = data();
        fresh.sessions.remove(1);
        app.set_data(fresh);

        assert_eq!(app.cursor, cursor);
        assert_eq!(selected_dir(&app), Some("main"));
    }

    #[test]
    fn fresh_data_keeps_the_search_and_the_open_dialog() {
        let mut app = app();
        app.handle_key(Key::Char('/'));
        app.handle_key(Key::Char('c'));
        app.handle_key(Key::Char('r'));
        app.handle_key(Key::Enter);
        app.handle_key(Key::Char('n'));
        app.handle_key(Key::Char('x'));

        let mut fresh = data();
        fresh.worktrees.insert(0, worktree("/repos/beta/main"));
        app.set_data(fresh);

        assert_eq!(app.query, "cr");
        assert_eq!(app.visible.len(), 2);
        assert_eq!(
            app.create_target().map(|(label, _)| label),
            Some("/repos/alpha")
        );
        assert!(matches!(&app.mode, Mode::Create { input, .. } if input == "x"));
    }

    #[test]
    fn the_dialog_stays_when_its_group_is_gone_and_says_so() {
        let mut app = App::new(Here::default(), 5);
        app.set_data(data());
        app.handle_key(Key::Char('n'));
        assert!(matches!(app.mode, Mode::Create { .. }));

        app.set_data(PickerData {
            sessions: Vec::new(),
            worktrees: vec![worktree("/repos/beta/main")],
            ..PickerData::default()
        });
        type_text(&mut app, "dy");

        assert_eq!(standing_of(&app), Some(Standing::Gone));
        assert!(matches!(&app.mode, Mode::Create { input, .. } if input == "dy"));
        assert_eq!(app.handle_key(Key::Enter), None);
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn the_cursor_goes_to_the_first_worktree_that_comes_in_and_stays_where_i_put_it() {
        let empty = || PickerData {
            listing: Listing::First,
            ..PickerData::default()
        };
        let mut app = App::new(here(), 5);
        app.set_data(empty());
        assert_eq!(app.selected_row(), Some(Row::Group(0)));

        app.set_data(data());
        assert_eq!(selected_dir(&app), Some("feat-login"));

        let mut app = App::new(here(), 5);
        app.handle_key(Key::Enter);
        app.set_data(data());
        assert_eq!(selected_dir(&app), Some("feat-login"));

        let mut app = App::new(here(), 5);
        app.set_data(empty());
        app.handle_key(Key::Char('g'));
        app.set_data(data());
        assert_eq!(app.selected_row(), Some(Row::Group(0)));
    }

    fn measured(path: &str, build_dirs: Vec<(&str, u64)>) -> PickerWorktree {
        PickerWorktree {
            build_dirs: Some(
                build_dirs
                    .into_iter()
                    .map(|(path, bytes)| PickerBuildDir {
                        path: PathBuf::from(path),
                        bytes,
                    })
                    .collect(),
            ),
            ..worktree(path)
        }
    }

    #[test]
    fn a_worktree_that_is_gone_or_out_of_reach_is_not_cleaned_and_says_which() {
        for (directory, says) in [
            (Directory::Gone, "the worktree is gone"),
            (Directory::Unreachable, "the worktree cannot be reached"),
        ] {
            let mut app = app();
            app.sessions[0].directory = directory;
            let row = Row::Session {
                group: 0,
                session: 0,
            };

            let refused = app.clean_action(row);

            assert!(matches!(refused, Err(Refusal::Status(said)) if said == says));
        }
    }

    #[test]
    fn x_asks_first_and_y_cleans_the_selected_worktree() {
        let mut app = app();
        let mut fresh = data();
        fresh.worktrees = vec![measured("/repos/alpha/main", vec![("target", 2048)])];
        app.set_data(fresh);
        app.handle_key(Key::Char('G'));

        app.handle_key(Key::Char('x'));
        assert!(matches!(app.mode, Mode::Confirm(_)));
        assert!(app.take_actions().is_empty());

        app.handle_key(Key::Char('y'));
        assert_eq!(app.mode, Mode::Normal);
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::Clean { worktree, name, .. }]
                if worktree == Path::new("/repos/alpha/main") && name == "main"
        ));
        assert!(app.take_actions().is_empty());

        let mut cleaned = Cleaned {
            path: PathBuf::from("/repos/alpha/main"),
            bytes: 2048,
            kept: Vec::new(),
        };
        app.finish(&actions[0], Ok(Done::Freed(cleaned.clone())));
        assert_eq!(app.notice.as_deref(), Some("freed 2.0 KB in main"));
        cleaned.kept = vec!["api/target".into(), "target".into()];
        app.finish(&actions[0], Ok(Done::Freed(cleaned)));
        assert_eq!(
            app.notice.as_deref(),
            Some("freed 2.0 KB in main, kept api/target, target: may hold a repository")
        );
    }

    #[test]
    fn esc_cancels_cleaning() {
        let mut app = app();
        app.handle_key(Key::Char('G'));
        app.handle_key(Key::Char('x'));
        app.handle_key(Key::Esc);

        assert_eq!(app.mode, Mode::Normal);
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn x_on_a_worktree_without_build_dirs_only_says_so() {
        let mut app = app();
        let mut fresh = data();
        fresh.worktrees = vec![measured("/repos/alpha/main", Vec::new())];
        app.set_data(fresh);
        app.handle_key(Key::Char('G'));

        app.handle_key(Key::Char('x'));

        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.notice.as_deref(), Some("no build directories in main"));
    }

    #[test]
    fn a_failed_clean_shows_the_error() {
        let mut app = app();
        let action = Action::Clean {
            worktree: PathBuf::from("/repos/alpha/main"),
            name: "main".to_string(),
            build_dirs: None,
        };

        app.finish(&action, Err("permission denied".to_string()));

        assert_eq!(
            app.status.as_deref(),
            Some("cleaning main failed: permission denied")
        );
    }

    #[test]
    fn worktrees_are_called_by_their_path_below_the_group() {
        let mut app = App::new(Here::default(), 5);
        app.set_data(PickerData {
            sessions: Vec::new(),
            worktrees: vec![
                worktree("/git/kannika/siege/main"),
                worktree("/git/kannika/dave/main"),
                worktree("/git/kannika/dave/octocrab"),
            ],
            projects: vec![project("/git/kannika", "kannika", &[])],
            ..PickerData::default()
        });

        let labels: Vec<String> = app
            .visible
            .iter()
            .map(|&index| app.label_of(app.rows.rows[index]))
            .collect();
        assert_eq!(
            labels,
            vec!["kannika", "dave/main", "dave/octocrab", "siege/main"]
        );

        for c in "/siege".chars() {
            app.handle_key(Key::Char(c));
        }
        assert_eq!(app.visible.len(), 2);
    }

    #[test]
    fn space_marks_rows_and_d_deletes_all_of_them_after_one_question() {
        let mut app = app();
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Char(' '));
        assert_eq!(app.marked_count(), 2);
        assert_eq!(selected_dir(&app), Some("main"));

        app.handle_key(Key::Char('d'));
        let Mode::ConfirmAll(asked) = &app.mode else {
            panic!("expected one question for both rows");
        };
        assert_eq!(asked.len(), 2);
        app.handle_key(Key::Char('n'));
        assert!(app.take_actions().is_empty());
        assert_eq!(app.marked_count(), 2);

        app.handle_key(Key::Char('d'));
        app.handle_key(Key::Char('y'));
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [
                Action::DeleteSession { session: first, force: false, .. },
                Action::DeleteSession { session: second, force: false, .. },
            ]
                if first.id.as_str() == "feat/login" && second.id.as_str() == "fix/crash"
        ));
        assert_eq!(app.notice.as_deref(), Some("deleting 2 rows…"));
        assert_eq!(app.marked_count(), 0);
    }

    #[test]
    fn space_on_a_group_marks_its_rows_and_esc_unmarks_before_it_quits() {
        let mut app = app();
        app.handle_key(Key::Char('g'));
        app.handle_key(Key::Char(' '));
        assert_eq!(app.marked_count(), 3);

        app.handle_key(Key::Char('g'));
        app.handle_key(Key::Char(' '));
        assert_eq!(app.marked_count(), 0);

        app.handle_key(Key::Char(' '));
        assert_eq!(app.marked_count(), 1);
        assert_eq!(app.handle_key(Key::Esc), None);
        assert_eq!(app.marked_count(), 0);
        assert_eq!(app.handle_key(Key::Esc), Some(Choice::Quit));
    }

    #[test]
    fn marked_rows_an_action_does_not_apply_to_are_left_out() {
        let mut app = app();
        app.sessions[0].directory = Directory::Gone;
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Char('x'));

        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(
            app.status.as_deref(),
            Some("nothing to do for the marked rows")
        );
    }

    #[test]
    fn d_asks_first_and_y_deletes_the_selected_session_or_worktree() {
        let mut app = app();
        app.handle_key(Key::Char('d'));
        assert!(matches!(
            &app.mode,
            Mode::Confirm(Action::DeleteSession { force: false, .. })
        ));
        app.handle_key(Key::Char('n'));
        assert!(app.take_actions().is_empty());

        app.handle_key(Key::Char('d'));
        app.handle_key(Key::Enter);
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::DeleteSession { session, force: false, .. }] if session.id.as_str() == "feat/login"
        ));
        assert_eq!(app.notice.as_deref(), Some("deleting feat-login…"));
        app.finish(&actions[0], Ok(Done::Deleted));
        assert_eq!(app.notice.as_deref(), Some("deleted feat-login"));

        app.handle_key(Key::Char('G'));
        app.handle_key(Key::Char('d'));
        app.handle_key(Key::Char('y'));
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::DeleteWorktree { worktree, force: false }] if worktree.dir_name() == "main"
        ));
        app.finish(&actions[0], Err("it has uncommitted changes".to_string()));
        assert_eq!(
            app.status.as_deref(),
            Some("deleting main failed: it has uncommitted changes")
        );
    }

    #[test]
    fn shift_d_asks_first_and_y_force_deletes_the_selected_row() {
        let mut app = app();
        app.handle_key(Key::Char('D'));
        app.handle_key(Key::Char('y'));
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::DeleteSession { session, force: true, .. }] if session.id.as_str() == "feat/login"
        ));
        assert_eq!(app.notice.as_deref(), Some("force deleting feat-login…"));
    }

    /// An app with a session whose branch is merged as #83, which `M` marked and I agreed to delete.
    fn deleting_what_was_merged() -> App {
        let mut app = app_with(with_pull_request(
            "/repos/alpha/feat-login",
            PickerPullRequestState::Merged,
            false,
        ));
        app.handle_key(Key::Char('M'));
        assert_eq!(app.marked_count(), 1);
        app.handle_key(Key::Char('d'));
        app.handle_key(Key::Char('y'));
        app
    }

    fn checked(pull_request: CheckedPullRequest) -> Result<Vec<CheckedBranch>, String> {
        Ok(vec![CheckedBranch {
            repository: login().repository,
            branch: login().branch,
            pull_request,
        }])
    }

    #[test]
    fn shift_m_marks_the_rows_whose_pull_request_is_merged_and_they_go_once_the_forge_says_so_again()
     {
        let mut app = deleting_what_was_merged();
        assert!(app.take_actions().is_empty());
        let mut checks = app.take_checks();
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].branches(), [login()]);

        app.checked(
            checks.remove(0),
            checked(CheckedPullRequest::Merged { number: 83 }),
        );

        assert!(matches!(
            &app.take_actions()[..],
            [Action::DeleteSession { session, .. }] if session.id.as_str() == "feat/login"
        ));

        let mut app = app_with(with_pull_request(
            "/repos/alpha/feat-login",
            PickerPullRequestState::Open,
            false,
        ));
        app.handle_key(Key::Char('M'));
        assert_eq!(app.marked_count(), 0);
        assert_eq!(app.notice.as_deref(), Some("no merged pull requests shown"));
    }

    #[test]
    fn a_row_that_shift_m_marked_stays_when_its_branch_has_a_newer_pull_request() {
        let mut app = deleting_what_was_merged();
        let check = app.take_checks().remove(0);

        app.checked(check, checked(CheckedPullRequest::Open { number: 91 }));

        assert!(app.take_actions().is_empty());
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(
            app.status.as_deref(),
            Some("left out feat-login: #91 is open")
        );
    }

    #[test]
    fn when_the_forge_does_not_answer_i_say_what_happens_once_i_am_done_with_what_i_am_at() {
        let not_answered = || {
            checked(CheckedPullRequest::NotAnswered {
                error: ForgeError::Unreachable {
                    reason: "timed out".to_string(),
                },
            })
        };
        let mut app = deleting_what_was_merged();
        let check = app.take_checks().remove(0);
        app.handle_key(Key::Char('/'));

        app.checked(check, not_answered());
        assert_eq!(app.mode, Mode::Search);
        app.handle_key(Key::Enter);
        let Mode::ConfirmNotChecked(asked) = &app.mode else {
            panic!("it asks: {:?}", app.mode);
        };
        assert_eq!(asked.reason, "its forge did not answer: timed out");
        app.handle_key(Key::Enter);
        type_text(&mut app, "/my inbox");
        assert!(app.take_actions().is_empty());
        assert!(matches!(app.mode, Mode::ConfirmNotChecked(_)));
        app.handle_key(Key::Char('Y'));
        assert_eq!(app.take_actions().len(), 1);
        assert!(app.take_checks().is_empty());

        let mut app = deleting_what_was_merged();
        let check = app.take_checks().remove(0);
        app.checked(check, not_answered());
        app.handle_key(Key::Esc);
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn a_row_that_i_marked_by_hand_is_not_checked() {
        let mut app = app_with(with_pull_request(
            "/repos/alpha/feat-login",
            PickerPullRequestState::Merged,
            false,
        ));
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Char('d'));
        app.handle_key(Key::Char('y'));

        assert!(app.take_checks().is_empty());
        assert_eq!(app.take_actions().len(), 1);
    }

    #[test]
    fn a_worktree_of_a_workspace_is_not_deleted_and_says_why() {
        let adopted = || PickerWorktree {
            workspace: Some("kp/login".parse().unwrap()),
            ..worktree("/repos/alpha/login")
        };
        for key in ['d', 'D'] {
            let mut app = app_with(adopted());
            app.handle_key(Key::Char('G'));
            app.handle_key(Key::Char(key));
            assert_eq!(app.mode, Mode::Normal);
            assert_eq!(
                app.status.as_deref(),
                Some("login is the workspace kp/login, which `komrade workspace rm` removes")
            );
        }

        let mut app = app_with(adopted());
        app.handle_key(Key::Char('g'));
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Char('d'));
        assert!(matches!(&app.mode, Mode::ConfirmAll(actions) if actions.len() == 2));
        assert_eq!(
            app.notice.as_deref(),
            Some("left out kp/login: `komrade workspace rm` removes a workspace")
        );
    }

    #[test]
    fn a_tmux_session_that_runs_on_where_a_worktree_was_is_said() {
        let mut app = app();
        app.notice = Some("deleted main".to_string());

        app.say_left_running(&[]);
        assert_eq!(app.notice.as_deref(), Some("deleted main"));
        app.say_left_running(&["notes".to_string()]);

        assert_eq!(
            app.notice.as_deref(),
            Some("deleted main; the tmux session notes runs on in the directory that is gone")
        );
    }

    fn clone(path: &str) -> PickerWorktree {
        PickerWorktree {
            kind: PickerWorktreeKind::Clone,
            branch: Some("master".to_string()),
            ..worktree(path)
        }
    }

    fn type_text(app: &mut App, typed: &str) {
        for c in typed.chars() {
            app.handle_key(Key::Char(c));
        }
    }

    #[test]
    fn d_on_a_clone_refuses_and_deletes_nothing() {
        let mut app = app_with(clone("/repos/alpha/gcloud-sdk-rs"));
        app.handle_key(Key::Char('G'));

        app.handle_key(Key::Char('d'));

        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(
            app.status.as_deref(),
            Some("gcloud-sdk-rs is a clone, not a worktree; D deletes it once you type its name")
        );
        assert!(app.take_actions().is_empty());
    }

    /// An app with the cursor on the clone `gcloud-sdk-rs`, asking for its
    /// name.
    fn asking_for_the_clone_name() -> App {
        let mut app = app_with(clone("/repos/alpha/gcloud-sdk-rs"));
        app.handle_key(Key::Char('G'));
        app.handle_key(Key::Char('D'));
        app
    }

    #[test]
    fn shift_d_on_a_clone_asks_for_its_name() {
        let app = asking_for_the_clone_name();

        assert!(matches!(
            &app.mode,
            Mode::ConfirmByName { action: Action::DeleteClone { clone }, typed }
                if clone.dir_name() == "gcloud-sdk-rs" && typed.is_empty()
        ));
    }

    #[test]
    fn a_wrong_name_deletes_nothing_and_keeps_asking() {
        let mut app = asking_for_the_clone_name();

        type_text(&mut app, "gcloud-sdk");
        app.handle_key(Key::Enter);

        assert!(matches!(&app.mode, Mode::ConfirmByName { typed, .. } if typed == "gcloud-sdk"));
        assert_eq!(
            app.status.as_deref(),
            Some("type gcloud-sdk-rs to force delete it")
        );
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn y_is_typed_into_the_name_and_does_not_answer() {
        let mut app = asking_for_the_clone_name();

        app.handle_key(Key::Char('y'));
        app.handle_key(Key::Enter);

        assert!(matches!(&app.mode, Mode::ConfirmByName { typed, .. } if typed == "y"));
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn backspace_takes_back_the_last_typed_character() {
        let mut app = asking_for_the_clone_name();

        type_text(&mut app, "gcx");
        app.handle_key(Key::Backspace);

        assert!(matches!(&app.mode, Mode::ConfirmByName { typed, .. } if typed == "gc"));
    }

    #[test]
    fn esc_cancels_deleting_the_clone() {
        let mut app = asking_for_the_clone_name();

        type_text(&mut app, "gcloud-sdk-rs");
        app.handle_key(Key::Esc);

        assert_eq!(app.mode, Mode::Normal);
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn the_exact_name_force_deletes_the_clone() {
        let mut app = asking_for_the_clone_name();

        type_text(&mut app, "gcloud-sdk-rs");
        app.handle_key(Key::Enter);

        assert_eq!(app.mode, Mode::Normal);
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::DeleteClone { clone }] if clone.path == Path::new("/repos/alpha/gcloud-sdk-rs")
        ));
        assert_eq!(app.notice.as_deref(), Some("force deleting gcloud-sdk-rs…"));
    }

    #[test]
    fn marked_clones_are_left_out_of_deleting_several_rows() {
        let mut app = app();
        let mut fresh = data();
        fresh.worktrees.push(clone("/repos/alpha/gcloud-sdk-rs"));
        app.set_data(fresh);
        app.handle_key(Key::Char('g'));
        app.handle_key(Key::Char(' '));
        assert_eq!(app.marked_count(), 4);

        app.handle_key(Key::Char('D'));
        let Mode::ConfirmAll(asked) = &app.mode else {
            panic!("expected one question for the rows that are not clones");
        };
        assert_eq!(asked.len(), 3);
        assert!(!asked.iter().any(Action::asks_for_its_name));
        assert_eq!(
            app.notice.as_deref(),
            Some("left out gcloud-sdk-rs: a clone is deleted on its own, by typing its name")
        );

        let mut app = app_with(clone("/repos/alpha/gcloud-sdk-rs"));
        app.handle_key(Key::Char('G'));
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Char('D'));
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(
            app.status.as_deref(),
            Some("left out gcloud-sdk-rs: a clone is deleted on its own, by typing its name")
        );
    }

    #[test]
    fn d_on_a_group_does_nothing() {
        let mut app = app();
        app.handle_key(Key::Char('g'));
        app.handle_key(Key::Char('d'));
        assert_eq!(app.mode, Mode::Normal);
    }

    fn login() -> BranchToCheck {
        BranchToCheck {
            repository: "github.com/acme/app".parse().unwrap(),
            branch: "feat/login".to_string(),
        }
    }

    fn with_pull_request(
        path: &str,
        state: PickerPullRequestState,
        is_draft: bool,
    ) -> PickerWorktree {
        PickerWorktree {
            pull_request: Some(PickerPullRequest {
                number: 83,
                title: "add login".to_string(),
                state,
                is_draft,
                base: Some("main".to_string()),
                url: "https://github.com/acme/app/pull/83".to_string(),
            }),
            change: Some(login()),
            ..worktree(path)
        }
    }

    fn app_with(worktree: PickerWorktree) -> App {
        let mut app = app();
        let mut fresh = data();
        fresh.worktrees = vec![worktree];
        app.set_data(fresh);
        app
    }

    #[test]
    fn m_says_that_merging_is_not_there() {
        let mut app = app_with(with_pull_request(
            "/repos/alpha/feat-login",
            PickerPullRequestState::Open,
            false,
        ));

        app.handle_key(Key::Char('m'));

        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(
            app.status.as_deref(),
            Some("merging is not there for now: merge #83 on its page")
        );
    }

    #[test]
    fn m_says_of_what_is_not_an_open_pull_request_what_it_is() {
        let mut app = app();
        app.handle_key(Key::Char('m'));
        assert_eq!(
            app.status.as_deref(),
            Some("no pull request known for feat-login")
        );

        for (state, is_draft, message) in [
            (PickerPullRequestState::Open, true, "#83 is draft"),
            (PickerPullRequestState::Merged, false, "#83 is merged"),
            (PickerPullRequestState::Closed, false, "#83 is closed"),
        ] {
            let mut app = app_with(with_pull_request(
                "/repos/alpha/feat-login",
                state,
                is_draft,
            ));
            app.handle_key(Key::Char('m'));
            assert_eq!(app.mode, Mode::Normal);
            assert_eq!(app.status.as_deref(), Some(message));
        }
    }

    #[test]
    fn enter_opens_a_tmux_session_and_actions_leave_it_alone() {
        let mut app = app();
        let mut fresh = data();
        fresh.tmux_sessions = vec![PickerTmuxSession {
            name: "notes".to_string(),
            attached: false,
            windows: Vec::new(),
        }];
        app.set_data(fresh);
        app.handle_key(Key::Char('G'));
        assert_eq!(app.selected_tmux(), Some("notes"));

        for action in ['x', 'd', 'm'] {
            app.handle_key(Key::Char(action));
            assert_eq!(app.mode, Mode::Normal);
        }
        assert_eq!(
            app.handle_key(Key::Enter),
            Some(Choice::OpenTmux("notes".to_string()))
        );
    }

    #[test]
    fn sizes_use_the_largest_fitting_unit() {
        assert_eq!(App::size(512), "512 B");
        assert_eq!(App::size(1536), "1.5 KB");
        assert_eq!(App::size(5 << 20), "5.0 MB");
        assert_eq!(App::size(3 << 30), "3.0 GB");
    }

    #[test]
    fn q_quits() {
        let mut app = app();
        assert_eq!(app.handle_key(Key::Char('q')), Some(Choice::Quit));
    }
}
