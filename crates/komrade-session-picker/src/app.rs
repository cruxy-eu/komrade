use crate::Cleaned;
use crate::rows::{
    Directory, Group, PickerBuildDir, PickerData, PickerPullRequest, PickerPullRequestState,
    PickerSession, PickerTmuxSession, PickerWorktree, PickerWorktreeKind, Row, Rows, tilde_path,
};
use crate::search::Query;
use komrade_session::{Session, SessionId};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::cell::Cell;
use std::path::{Path, PathBuf};

/// What the user picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Open(Session),
    /// Open a worktree that has no komrade session.
    OpenWorktree(PickerWorktree),
    /// Open the tmux session of this name, one komrade did not start.
    OpenTmux(String),
    /// Start a session described by `prompt`, as a sibling of the worktree at `cwd`.
    Create {
        cwd: PathBuf,
        prompt: String,
    },
    Quit,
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
    /// Remove a session: its worktree, its tmux session and its entry.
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
    /// Merge the pull request of the worktree at `worktree` on GitHub, then
    /// bring the local branch it merges into up to date.
    Merge {
        worktree: PathBuf,
        /// The worktree's directory name, for messages.
        name: String,
        pull_request: PickerPullRequest,
    },
}

impl Action {
    /// The directory name of what the action works on, for messages.
    pub(crate) fn name(&self) -> &str {
        match self {
            Action::Clean { name, .. } => name,
            Action::DeleteSession { session, .. } => session.dir_name().unwrap_or("-"),
            Action::DeleteWorktree { worktree, .. } => worktree.dir_name(),
            Action::DeleteClone { clone } => clone.dir_name(),
            Action::Merge { name, .. } => name,
        }
    }

    /// Whether the action runs only once the name of what it works on is
    /// typed, never with a yes, nor for several rows at once.
    pub(crate) fn asks_for_its_name(&self) -> bool {
        matches!(self, Action::DeleteClone { .. })
    }

    fn doing(&self) -> &'static str {
        match self {
            Action::Clean { .. } => "cleaning",
            Action::DeleteSession { force: true, .. }
            | Action::DeleteWorktree { force: true, .. }
            | Action::DeleteClone { .. } => "force deleting",
            Action::DeleteSession { .. } | Action::DeleteWorktree { .. } => "deleting",
            Action::Merge { .. } => "merging",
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
            Action::Merge { .. } => "merge",
        }
    }
}

/// How an action ended well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Done {
    /// Build directories were deleted.
    Freed(Cleaned),
    Deleted,
    /// The pull request was merged; `local_problem` is why the local
    /// branch it merged into could not be brought up to date, if so.
    Merged {
        local_problem: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mode {
    Normal,
    Search,
    Create {
        group: usize,
        input: String,
        /// Whether esc quits the picker instead of closing the dialog:
        /// when the picker was opened for the dialog.
        quit_on_esc: bool,
    },
    /// Asking before `Action` runs.
    Confirm(Action),
    /// Asking before the actions on every marked row run.
    ConfirmAll(Vec<Action>),
    /// Asking for the name of what `action` works on, `typed` so far,
    /// before it runs.
    ConfirmByName {
        action: Action,
        typed: String,
    },
}

/// Why a row gets no action.
enum Refusal {
    /// The action means nothing for this kind of row.
    NotApplicable,
    /// Something is in the way, said as an error.
    Status(String),
    /// There is nothing to do, said as a remark.
    Notice(String),
}

/// What a row stands for, to find it again after the data changed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RowKey {
    Group(PathBuf),
    Session(SessionId),
    Worktree(PathBuf),
    Tmux(String),
}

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
    /// The first row the list showed when it was last drawn, so the list
    /// only scrolls when the cursor leaves what is on screen.
    pub(crate) list_offset: Cell<usize>,
    /// The rows marked with space or `M`; `x`, `d`, `D` and `m` work on
    /// all of them.
    marked: Vec<RowKey>,
    pub(crate) mode: Mode,
    pub(crate) query: String,
    pub(crate) status: Option<String>,
    /// What an action is doing or did.
    pub(crate) notice: Option<String>,
    /// Confirmed actions the picker has yet to start.
    actions: Vec<Action>,
    /// Whether the first read has arrived.
    pub(crate) loaded: bool,
    /// The directory to start a session in: the dialog opens in its group
    /// once that is listed, unless a key was pressed first.
    new_in: Option<PathBuf>,
    current_worktree: Option<PathBuf>,
}

impl App {
    /// An empty picker, waiting for its first read. It lists up to
    /// `recent_count` of what was opened last on top.
    pub(crate) fn new(current_worktree: Option<PathBuf>, recent_count: usize) -> Self {
        Self {
            sessions: Vec::new(),
            worktrees: Vec::new(),
            tmux_sessions: Vec::new(),
            recent_count,
            preview: None,
            rows: Rows::build(&[], &[], &[], &[], &[], 0, current_worktree.as_deref()),
            visible: Vec::new(),
            cursor: 0,
            list_offset: Cell::new(0),
            marked: Vec::new(),
            mode: Mode::Normal,
            query: String::new(),
            status: None,
            notice: None,
            actions: Vec::new(),
            loaded: false,
            new_in: None,
            current_worktree,
        }
    }

    /// Open the dialog starting a session in the group of `dir` as soon as
    /// it is listed.
    pub(crate) fn new_session_in(mut self, dir: PathBuf) -> Self {
        self.new_in = Some(dir);
        self
    }

    /// Show `data`, keeping the selection, the search and an open dialog
    /// where what they point at is still there.
    pub(crate) fn set_data(&mut self, data: PickerData) {
        let selected = self
            .selected_row()
            .map(|row| (self.key_of(row), self.is_recent(row)));
        let create_in = match &self.mode {
            Mode::Create { group, .. } => Some(self.rows.groups[*group].path.clone()),
            _ => None,
        };

        self.sessions = data.sessions;
        self.worktrees = data.worktrees;
        self.tmux_sessions = data.tmux_sessions;
        self.rows = Rows::build(
            &self.sessions,
            &self.worktrees,
            &data.projects,
            &self.tmux_sessions,
            &data.recent,
            self.recent_count,
            self.current_worktree.as_deref(),
        );
        self.refilter();
        let keys: Vec<RowKey> = self.rows.rows.iter().map(|row| self.key_of(*row)).collect();
        self.marked.retain(|key| keys.contains(key));

        let found = selected.and_then(|(key, recent)| {
            self.visible.iter().position(|&index| {
                let row = self.rows.rows[index];
                self.is_recent(row) == recent && self.key_of(row) == key
            })
        });
        if let Some(cursor) = found {
            self.cursor = cursor;
        } else if !self.loaded {
            self.cursor = self
                .visible
                .iter()
                .position(|&index| !matches!(self.rows.rows[index], Row::Group(_)))
                .unwrap_or(0);
        }

        if let Some(path) = create_in {
            let still_there = self
                .rows
                .groups
                .iter()
                .position(|group| group.path == path && group.create_from.is_some());
            match (still_there, &mut self.mode) {
                (Some(index), Mode::Create { group, .. }) => *group = index,
                _ => self.mode = Mode::Normal,
            }
        }
        if let Some(dir) = &self.new_in {
            match self.rows.group_at(dir) {
                Some(group) if self.rows.groups[group].create_from.is_some() => {
                    self.mode = Mode::Create {
                        group,
                        input: String::new(),
                        quit_on_esc: true,
                    };
                    self.status = None;
                    self.new_in = None;
                }
                _ if !self.loaded => {
                    self.status = Some(format!(
                        "no project to start a session in at {}",
                        tilde_path(dir)
                    ));
                }
                _ => {}
            }
        }
        self.loaded = true;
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
            let mut fields = vec![tilde_path(path)];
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
                let mut fields = at(&session.path);
                fields.push(session.branch.clone());
                fields.push(session.prompt.clone());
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
                self.member_label(group, &self.sessions[session].session.path)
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

    /// The confirmed actions, each handed out once.
    pub(crate) fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    /// Show how `action` ended.
    pub(crate) fn finish(&mut self, action: &Action, result: Result<Done, String>) {
        let name = action.name();
        match result {
            Ok(Done::Freed(Cleaned { bytes, kept })) => {
                let mut notice = format!("freed {} in {name}", Self::size(bytes));
                if !kept.is_empty() {
                    let kept: Vec<_> = kept.iter().map(|it| it.to_string_lossy()).collect();
                    let kept = kept.join(", ");
                    notice.push_str(&format!(", kept {kept}: may hold a repository"));
                }
                self.notice = Some(notice);
            }
            Ok(Done::Deleted) => self.notice = Some(format!("deleted {name}")),
            Ok(Done::Merged { local_problem }) => {
                let Action::Merge { pull_request, .. } = action else {
                    return;
                };
                let (number, base) = (pull_request.number, &pull_request.base);
                match local_problem {
                    None => self.notice = Some(format!("merged #{number} into {base}")),
                    Some(problem) => {
                        self.notice = None;
                        self.status = Some(format!(
                            "merged #{number}, but updating local {base} failed: {problem}"
                        ));
                    }
                }
            }
            Err(message) => {
                self.notice = None;
                self.status = Some(format!("{} {name} failed: {message}", action.doing()));
            }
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
        self.worktrees
            .iter()
            .find(|worktree| worktree.path == path)
            .and_then(|worktree| worktree.pull_request.as_ref())
    }

    /// The build directories of the worktree at `path`, when measured.
    pub(crate) fn build_dirs_at(&self, path: &Path) -> Option<&[PickerBuildDir]> {
        self.worktrees
            .iter()
            .find(|worktree| worktree.path == path)
            .and_then(|worktree| worktree.build_dirs.as_deref())
    }

    /// What the build directories of the worktree at `path` take
    /// together, when it has any and they are measured.
    pub(crate) fn build_size_at(&self, path: &Path) -> Option<u64> {
        self.worktrees
            .iter()
            .find(|worktree| worktree.path == path)
            .and_then(PickerWorktree::build_size)
    }

    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> Option<Choice> {
        self.new_in = None;
        self.status = None;
        self.notice = None;
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(Choice::Quit);
        }
        match self.mode {
            Mode::Normal => self.handle_normal(key),
            Mode::Search => {
                self.handle_search(key);
                None
            }
            Mode::Create { .. } => self.handle_create(key),
            Mode::Confirm(_) | Mode::ConfirmAll(_) => {
                self.handle_confirm(key);
                None
            }
            Mode::ConfirmByName { .. } => {
                self.handle_confirm_by_name(key);
                None
            }
        }
    }

    fn handle_normal(&mut self, key: KeyEvent) -> Option<Choice> {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.move_cursor(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_cursor(-1),
            KeyCode::Char('g') => self.cursor = 0,
            KeyCode::Char('G') => self.cursor = self.visible.len().saturating_sub(1),
            KeyCode::Char('/') => self.mode = Mode::Search,
            KeyCode::Char('n') | KeyCode::Char('i') => self.open_create(),
            KeyCode::Char(' ') => self.toggle_mark(),
            KeyCode::Char('M') => self.mark_merged(),
            KeyCode::Char('x') => self.open_action(Self::clean_action),
            KeyCode::Char('d') => self.open_action(Self::delete_action),
            KeyCode::Char('D') => self.open_action(Self::force_delete_action),
            KeyCode::Char('m') => self.open_action(Self::merge_action),
            KeyCode::Enter => return self.activate(),
            KeyCode::Esc if !self.marked.is_empty() => self.marked.clear(),
            KeyCode::Char('q') | KeyCode::Esc => return Some(Choice::Quit),
            _ => {}
        }
        None
    }

    fn activate(&mut self) -> Option<Choice> {
        match self.selected_row()? {
            Row::Session { session, .. } => {
                Some(Choice::Open(self.sessions[session].session.clone()))
            }
            Row::Worktree { worktree, .. } => {
                Some(Choice::OpenWorktree(self.worktrees[worktree].clone()))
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
                self.marked.push(key);
            }
        }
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
                Err(Refusal::NotApplicable) => {}
            }
            return;
        }
        let (by_name, actions): (Vec<Action>, Vec<Action>) = self
            .rows
            .rows
            .iter()
            .filter(|row| !self.is_recent(**row) && self.is_marked(**row))
            .filter_map(|row| action(self, *row).ok())
            .partition(Action::asks_for_its_name);
        let left_out = (!by_name.is_empty()).then(|| {
            let names: Vec<&str> = by_name.iter().map(Action::name).collect();
            format!(
                "left out {}: a clone is deleted on its own, by typing its name",
                names.join(", ")
            )
        });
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
                Ok((entry.session.path.clone(), entry.dir_name().to_string()))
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

    fn merge_action(&self, row: Row) -> Result<Action, Refusal> {
        let (worktree, name) = self.worktree_of(row)?;
        let Some(pull_request) = self.pull_request_at(&worktree).cloned() else {
            return Err(Refusal::Status(format!("no pull request known for {name}")));
        };
        if pull_request.state != PickerPullRequestState::Open || pull_request.is_draft {
            return Err(Refusal::Status(format!(
                "#{} is {}",
                pull_request.number,
                pull_request.state_label()
            )));
        }
        Ok(Action::Merge {
            worktree,
            name,
            pull_request,
        })
    }

    fn handle_confirm(&mut self, key: KeyEvent) {
        let actions = match &self.mode {
            Mode::Confirm(action) => vec![action.clone()],
            Mode::ConfirmAll(actions) => actions.clone(),
            _ => return,
        };
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                self.notice = Some(match actions.as_slice() {
                    [action] => format!("{} {}…", action.doing(), action.name()),
                    actions => format!("{} {} rows…", actions[0].doing(), actions.len()),
                });
                self.actions.extend(actions);
                self.marked.clear();
                self.mode = Mode::Normal;
            }
            KeyCode::Char('n') | KeyCode::Esc => self.mode = Mode::Normal,
            _ => {}
        }
    }

    /// Take the name typed to confirm an action: only the exact name of
    /// what it works on runs it, and esc cancels.
    fn handle_confirm_by_name(&mut self, key: KeyEvent) {
        let Mode::ConfirmByName { action, typed } = &mut self.mode else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.mode = Mode::Normal,
            KeyCode::Enter if typed.as_str() == action.name() => {
                let action = action.clone();
                self.notice = Some(format!("{} {}…", action.doing(), action.name()));
                self.actions.push(action);
                self.mode = Mode::Normal;
            }
            KeyCode::Enter => {
                self.status = Some(format!("type {} to {} it", action.name(), action.verb()));
            }
            KeyCode::Backspace => {
                typed.pop();
            }
            KeyCode::Char(c) => typed.push(c),
            _ => {}
        }
    }

    fn open_create(&mut self) {
        let Some(row) = self.selected_row() else {
            return;
        };
        let group = self.home_group(row);
        if self.rows.groups[group].create_from.is_some() {
            self.mode = Mode::Create {
                group,
                input: String::new(),
                quit_on_esc: false,
            };
        } else {
            self.status = Some("no usable worktree in this group to start from".to_string());
        }
    }

    fn handle_search(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.query.clear();
                self.mode = Mode::Normal;
                self.refilter();
            }
            KeyCode::Enter => self.mode = Mode::Normal,
            KeyCode::Backspace => {
                self.query.pop();
                self.refilter();
            }
            KeyCode::Char(c) => {
                self.query.push(c);
                self.refilter();
            }
            _ => {}
        }
    }

    fn handle_create(&mut self, key: KeyEvent) -> Option<Choice> {
        let Mode::Create {
            group,
            input,
            quit_on_esc,
        } = &mut self.mode
        else {
            return None;
        };
        match key.code {
            KeyCode::Esc if *quit_on_esc => Some(Choice::Quit),
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                None
            }
            KeyCode::Enter => {
                let prompt = input.trim().to_string();
                if prompt.is_empty() {
                    return None;
                }
                let cwd = self.rows.groups[*group].create_from.clone()?;
                Some(Choice::Create { cwd, prompt })
            }
            KeyCode::Backspace => {
                input.pop();
                None
            }
            KeyCode::Char(c) => {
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
        let last = self.visible.len() as isize - 1;
        self.cursor = (self.cursor as isize + delta).clamp(0, last) as usize;
    }

    pub(crate) fn selected_row(&self) -> Option<Row> {
        self.visible
            .get(self.cursor)
            .map(|&index| self.rows.rows[index])
    }

    pub(crate) fn create_target(&self) -> Option<(&str, &Path)> {
        let Mode::Create { group, .. } = &self.mode else {
            return None;
        };
        let group = &self.rows.groups[*group];
        Some((group.label.as_str(), group.create_from.as_deref()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recent::PickerRecent;
    use crate::rows::PickerProject;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn session(path: &str, branch: &str, prompt: &str, live: bool) -> PickerSession {
        PickerSession {
            session: Session::builder()
                .id(branch)
                .path(path)
                .branch(branch)
                .prompt(prompt)
                .created_at(Default::default())
                .build(),
            live,
            directory: Directory::at(Path::new(path)),
        }
    }

    fn worktree(path: &str) -> PickerWorktree {
        PickerWorktree {
            path: PathBuf::from(path),
            kind: PickerWorktreeKind::Linked,
            branch: Some("main".to_string()),
            live: false,
            build_dirs: None,
            pull_request: None,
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
            tmux_sessions: Vec::new(),
            recent: Vec::new(),
        }
    }

    fn app() -> App {
        let mut app = App::new(Some(PathBuf::from("/repos/alpha/main")), 5);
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
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(selected_dir(&app), Some("fix-crash"));
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(selected_dir(&app), Some("main"));
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(selected_dir(&app), Some("main"));
        app.handle_key(key(KeyCode::Char('g')));
        assert_eq!(app.selected_row(), Some(Row::Group(0)));
    }

    #[test]
    fn enter_opens_the_selected_session_or_worktree() {
        let mut app = app();
        let choice = app.handle_key(key(KeyCode::Enter));
        assert!(matches!(choice, Some(Choice::Open(s)) if s.branch == "feat/login"));

        app.handle_key(key(KeyCode::Char('G')));
        let choice = app.handle_key(key(KeyCode::Enter));
        assert!(matches!(choice, Some(Choice::OpenWorktree(w)) if w.dir_name() == "main"));
    }

    #[test]
    fn i_opens_the_dialog_and_enter_creates_next_to_the_current_worktree() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('i')));
        assert!(matches!(app.mode, Mode::Create { .. }));
        for c in "add logout".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        let choice = app.handle_key(key(KeyCode::Enter));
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
        app.handle_key(key(KeyCode::Char('i')));
        app.handle_key(key(KeyCode::Char('x')));
        assert_eq!(app.handle_key(key(KeyCode::Esc)), None);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn search_filters_rows_and_esc_clears() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('/')));
        app.handle_key(key(KeyCode::Char('c')));
        app.handle_key(key(KeyCode::Char('r')));
        assert_eq!(app.visible.len(), 2);
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(selected_dir(&app), Some("fix-crash"));
        app.handle_key(key(KeyCode::Char('/')));
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.visible.len(), 4);
    }

    fn search(app: &mut App, typed: &str) {
        app.handle_key(key(KeyCode::Char('/')));
        for c in typed.chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        app.handle_key(key(KeyCode::Enter));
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
        let mut app = App::new(None, 0);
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

        app.handle_key(key(KeyCode::Char('/')));
        app.handle_key(key(KeyCode::Esc));
        search(&mut app, "MAIN acme/bl");
        assert_eq!(shown(&app), vec!["acme", "blog/main"]);
    }

    #[test]
    fn a_project_is_found_by_its_alias_and_recent_rows_are_named_after_it() {
        let mut app = App::new(None, 5);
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
        app.handle_key(key(KeyCode::Char('/')));
        app.handle_key(key(KeyCode::Esc));
        search(&mut app, "#91");
        assert_eq!(shown(&app), Vec::<String>::new());
    }

    fn app_with_recent() -> App {
        let mut app = App::new(Some(PathBuf::from("/repos/alpha/main")), 5);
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

        let choice = app.handle_key(key(KeyCode::Enter));
        assert!(matches!(choice, Some(Choice::OpenWorktree(w)) if w.dir_name() == "main"));
    }

    #[test]
    fn a_row_marked_on_top_is_acted_on_once_and_n_creates_next_to_it() {
        let mut app = app_with_recent();
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Char('d')));
        assert!(matches!(&app.mode, Mode::ConfirmAll(actions) if actions.len() == 1));
        app.handle_key(key(KeyCode::Esc));

        app.handle_key(key(KeyCode::Char('n')));
        assert_eq!(
            app.create_target().map(|(label, _)| label),
            Some("/repos/alpha")
        );
    }

    #[test]
    fn fresh_data_keeps_the_selection_on_the_row_below_not_the_one_on_top() {
        let mut app = app_with_recent();
        app.handle_key(key(KeyCode::Char('G')));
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
        let mut app = App::new(None, 5).new_session_in(PathBuf::from("/work/acme/webshop"));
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
        assert_eq!(app.handle_key(key(KeyCode::Esc)), Some(Choice::Quit));
    }

    #[test]
    fn a_new_session_waits_for_its_project_until_a_key_is_pressed() {
        let mut app = App::new(None, 5).new_session_in(PathBuf::from("/repos/beta/main"));
        app.set_data(data());
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.status.is_some());

        let mut later = data();
        later.worktrees.push(worktree("/repos/beta/main"));
        app.set_data(later.clone());
        assert!(matches!(
            app.mode,
            Mode::Create {
                quit_on_esc: true,
                ..
            }
        ));

        let mut app = App::new(None, 5).new_session_in(PathBuf::from("/repos/beta/main"));
        app.set_data(data());
        app.handle_key(key(KeyCode::Char('j')));
        app.set_data(later);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn n_opens_the_dialog_like_i() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('n')));
        assert!(matches!(app.mode, Mode::Create { .. }));
    }

    #[test]
    fn before_the_first_read_there_is_nothing_to_pick() {
        let mut app = App::new(Some(PathBuf::from("/repos/alpha/main")), 5);
        assert!(!app.loaded);
        assert_eq!(app.handle_key(key(KeyCode::Enter)), None);
    }

    #[test]
    fn fresh_data_keeps_the_selection_on_the_same_entry() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('j')));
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
        app.handle_key(key(KeyCode::Char('j')));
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
        app.handle_key(key(KeyCode::Char('/')));
        app.handle_key(key(KeyCode::Char('c')));
        app.handle_key(key(KeyCode::Char('r')));
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Char('n')));
        app.handle_key(key(KeyCode::Char('x')));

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
    fn the_dialog_closes_when_its_group_is_gone() {
        let mut app = App::new(None, 5);
        app.set_data(data());
        app.handle_key(key(KeyCode::Char('n')));
        assert!(matches!(app.mode, Mode::Create { .. }));

        app.set_data(PickerData {
            sessions: Vec::new(),
            worktrees: vec![worktree("/repos/beta/main")],
            projects: Vec::new(),
            tmux_sessions: Vec::new(),
            recent: Vec::new(),
        });

        assert_eq!(app.mode, Mode::Normal);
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
        app.handle_key(key(KeyCode::Char('G')));

        app.handle_key(key(KeyCode::Char('x')));
        assert!(matches!(app.mode, Mode::Confirm(_)));
        assert!(app.take_actions().is_empty());

        app.handle_key(key(KeyCode::Char('y')));
        assert_eq!(app.mode, Mode::Normal);
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::Clean { worktree, name, .. }]
                if worktree == Path::new("/repos/alpha/main") && name == "main"
        ));
        assert!(app.take_actions().is_empty());

        let mut cleaned = Cleaned {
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
        app.handle_key(key(KeyCode::Char('G')));
        app.handle_key(key(KeyCode::Char('x')));
        app.handle_key(key(KeyCode::Esc));

        assert_eq!(app.mode, Mode::Normal);
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn x_on_a_worktree_without_build_dirs_only_says_so() {
        let mut app = app();
        let mut fresh = data();
        fresh.worktrees = vec![measured("/repos/alpha/main", Vec::new())];
        app.set_data(fresh);
        app.handle_key(key(KeyCode::Char('G')));

        app.handle_key(key(KeyCode::Char('x')));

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
        let mut app = App::new(None, 5);
        app.set_data(PickerData {
            sessions: Vec::new(),
            worktrees: vec![
                worktree("/git/kannika/siege/main"),
                worktree("/git/kannika/dave/main"),
                worktree("/git/kannika/dave/octocrab"),
            ],
            projects: vec![project("/git/kannika", "kannika", &[])],
            tmux_sessions: Vec::new(),
            recent: Vec::new(),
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
            app.handle_key(key(KeyCode::Char(c)));
        }
        assert_eq!(app.visible.len(), 2);
    }

    #[test]
    fn space_marks_rows_and_d_deletes_all_of_them_after_one_question() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.marked_count(), 2);
        assert_eq!(selected_dir(&app), Some("main"));

        app.handle_key(key(KeyCode::Char('d')));
        let Mode::ConfirmAll(asked) = &app.mode else {
            panic!("expected one question for both rows");
        };
        assert_eq!(asked.len(), 2);
        app.handle_key(key(KeyCode::Char('n')));
        assert!(app.take_actions().is_empty());
        assert_eq!(app.marked_count(), 2);

        app.handle_key(key(KeyCode::Char('d')));
        app.handle_key(key(KeyCode::Char('y')));
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [
                Action::DeleteSession { session: first, force: false, .. },
                Action::DeleteSession { session: second, force: false, .. },
            ]
                if first.branch == "feat/login" && second.branch == "fix/crash"
        ));
        assert_eq!(app.notice.as_deref(), Some("deleting 2 rows…"));
        assert_eq!(app.marked_count(), 0);
    }

    #[test]
    fn space_on_a_group_marks_its_rows_and_esc_unmarks_before_it_quits() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('g')));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.marked_count(), 3);

        app.handle_key(key(KeyCode::Char('g')));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.marked_count(), 0);

        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.marked_count(), 1);
        assert_eq!(app.handle_key(key(KeyCode::Esc)), None);
        assert_eq!(app.marked_count(), 0);
        assert_eq!(app.handle_key(key(KeyCode::Esc)), Some(Choice::Quit));
    }

    #[test]
    fn marked_rows_an_action_does_not_apply_to_are_left_out() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Char('m')));

        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(
            app.status.as_deref(),
            Some("nothing to do for the marked rows")
        );
    }

    #[test]
    fn d_asks_first_and_y_deletes_the_selected_session_or_worktree() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('d')));
        assert!(matches!(
            &app.mode,
            Mode::Confirm(Action::DeleteSession { force: false, .. })
        ));
        app.handle_key(key(KeyCode::Char('n')));
        assert!(app.take_actions().is_empty());

        app.handle_key(key(KeyCode::Char('d')));
        app.handle_key(key(KeyCode::Enter));
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::DeleteSession { session, force: false, .. }] if session.branch == "feat/login"
        ));
        assert_eq!(app.notice.as_deref(), Some("deleting feat-login…"));
        app.finish(&actions[0], Ok(Done::Deleted));
        assert_eq!(app.notice.as_deref(), Some("deleted feat-login"));

        app.handle_key(key(KeyCode::Char('G')));
        app.handle_key(key(KeyCode::Char('d')));
        app.handle_key(key(KeyCode::Char('y')));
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
        app.handle_key(key(KeyCode::Char('D')));
        app.handle_key(key(KeyCode::Char('y')));
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::DeleteSession { session, force: true, .. }] if session.branch == "feat/login"
        ));
        assert_eq!(app.notice.as_deref(), Some("force deleting feat-login…"));
    }

    #[test]
    fn shift_m_marks_the_rows_whose_pull_request_is_merged() {
        let mut app = app_with(with_pull_request(
            "/repos/alpha/feat-login",
            PickerPullRequestState::Merged,
            false,
        ));
        app.handle_key(key(KeyCode::Char('M')));
        assert_eq!(app.marked_count(), 1);

        app.handle_key(key(KeyCode::Char('d')));
        app.handle_key(key(KeyCode::Char('y')));
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::DeleteSession { session, .. }] if session.branch == "feat/login"
        ));

        let mut app = app_with(with_pull_request(
            "/repos/alpha/feat-login",
            PickerPullRequestState::Open,
            false,
        ));
        app.handle_key(key(KeyCode::Char('M')));
        assert_eq!(app.marked_count(), 0);
        assert_eq!(app.notice.as_deref(), Some("no merged pull requests shown"));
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
            app.handle_key(key(KeyCode::Char(c)));
        }
    }

    #[test]
    fn d_on_a_clone_refuses_and_deletes_nothing() {
        let mut app = app_with(clone("/repos/alpha/gcloud-sdk-rs"));
        app.handle_key(key(KeyCode::Char('G')));

        app.handle_key(key(KeyCode::Char('d')));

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
        app.handle_key(key(KeyCode::Char('G')));
        app.handle_key(key(KeyCode::Char('D')));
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
        app.handle_key(key(KeyCode::Enter));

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

        app.handle_key(key(KeyCode::Char('y')));
        app.handle_key(key(KeyCode::Enter));

        assert!(matches!(&app.mode, Mode::ConfirmByName { typed, .. } if typed == "y"));
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn backspace_takes_back_the_last_typed_character() {
        let mut app = asking_for_the_clone_name();

        type_text(&mut app, "gcx");
        app.handle_key(key(KeyCode::Backspace));

        assert!(matches!(&app.mode, Mode::ConfirmByName { typed, .. } if typed == "gc"));
    }

    #[test]
    fn esc_cancels_deleting_the_clone() {
        let mut app = asking_for_the_clone_name();

        type_text(&mut app, "gcloud-sdk-rs");
        app.handle_key(key(KeyCode::Esc));

        assert_eq!(app.mode, Mode::Normal);
        assert!(app.take_actions().is_empty());
    }

    #[test]
    fn the_exact_name_force_deletes_the_clone() {
        let mut app = asking_for_the_clone_name();

        type_text(&mut app, "gcloud-sdk-rs");
        app.handle_key(key(KeyCode::Enter));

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
        app.handle_key(key(KeyCode::Char('g')));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.marked_count(), 4);

        app.handle_key(key(KeyCode::Char('D')));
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
        app.handle_key(key(KeyCode::Char('G')));
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Char('D')));
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(
            app.status.as_deref(),
            Some("left out gcloud-sdk-rs: a clone is deleted on its own, by typing its name")
        );
    }

    #[test]
    fn d_on_a_group_does_nothing() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('g')));
        app.handle_key(key(KeyCode::Char('d')));
        assert_eq!(app.mode, Mode::Normal);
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
                base: "main".to_string(),
                url: "https://github.com/acme/app/pull/83".to_string(),
            }),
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
    fn m_asks_first_and_y_merges_the_open_pull_request() {
        let mut app = app_with(with_pull_request(
            "/repos/alpha/feat-login",
            PickerPullRequestState::Open,
            false,
        ));

        app.handle_key(key(KeyCode::Char('m')));
        assert!(matches!(&app.mode, Mode::Confirm(Action::Merge { .. })));
        app.handle_key(key(KeyCode::Char('y')));
        let actions = app.take_actions();
        assert!(matches!(
            &actions[..],
            [Action::Merge { worktree, pull_request, .. }]
                if worktree == Path::new("/repos/alpha/feat-login") && pull_request.number == 83
        ));

        app.finish(
            &actions[0],
            Ok(Done::Merged {
                local_problem: None,
            }),
        );
        assert_eq!(app.notice.as_deref(), Some("merged #83 into main"));

        app.finish(
            &actions[0],
            Ok(Done::Merged {
                local_problem: Some("not possible to fast-forward".to_string()),
            }),
        );
        assert_eq!(
            app.status.as_deref(),
            Some("merged #83, but updating local main failed: not possible to fast-forward")
        );
    }

    #[test]
    fn m_refuses_what_is_not_an_open_pull_request() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('m')));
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
            app.handle_key(key(KeyCode::Char('m')));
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
        app.handle_key(key(KeyCode::Char('G')));
        assert_eq!(app.selected_tmux(), Some("notes"));

        for action in ['x', 'd', 'm'] {
            app.handle_key(key(KeyCode::Char(action)));
            assert_eq!(app.mode, Mode::Normal);
        }
        assert_eq!(
            app.handle_key(key(KeyCode::Enter)),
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
        assert_eq!(app.handle_key(key(KeyCode::Char('q'))), Some(Choice::Quit));
    }
}
