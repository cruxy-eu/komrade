use crate::rows::{PickerSession, PickerWorktree, Row, Rows};
use komrade_session::Session;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::{Path, PathBuf};

/// What the user picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Open(Session),
    /// Open a worktree that has no komrade session.
    OpenWorktree(PickerWorktree),
    /// Start a session described by `prompt`, as a sibling of the worktree at `cwd`.
    Create {
        cwd: PathBuf,
        prompt: String,
    },
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mode {
    Normal,
    Search,
    Create { group: usize, input: String },
}

pub(crate) struct App {
    pub(crate) sessions: Vec<PickerSession>,
    pub(crate) worktrees: Vec<PickerWorktree>,
    pub(crate) rows: Rows,
    pub(crate) visible: Vec<usize>,
    pub(crate) cursor: usize,
    pub(crate) mode: Mode,
    pub(crate) query: String,
    pub(crate) status: Option<String>,
}

impl App {
    pub(crate) fn new(
        sessions: Vec<PickerSession>,
        worktrees: Vec<PickerWorktree>,
        groups: &[PathBuf],
        current_worktree: Option<PathBuf>,
    ) -> Self {
        let rows = Rows::build(&sessions, &worktrees, groups, current_worktree.as_deref());
        let visible: Vec<usize> = (0..rows.rows.len()).collect();
        let cursor = rows
            .rows
            .iter()
            .position(|row| !matches!(row, Row::Group(_)))
            .unwrap_or(0);
        Self {
            sessions,
            worktrees,
            rows,
            visible,
            cursor,
            mode: Mode::Normal,
            query: String::new(),
            status: None,
        }
    }

    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> Option<Choice> {
        self.status = None;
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
        }
    }

    fn handle_normal(&mut self, key: KeyEvent) -> Option<Choice> {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.move_cursor(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_cursor(-1),
            KeyCode::Char('g') => self.cursor = 0,
            KeyCode::Char('G') => self.cursor = self.visible.len().saturating_sub(1),
            KeyCode::Char('/') => self.mode = Mode::Search,
            KeyCode::Char('i') => self.open_create(),
            KeyCode::Enter => return self.activate(),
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
            Row::Group(_) => {
                self.open_create();
                None
            }
        }
    }

    fn open_create(&mut self) {
        let Some(row) = self.selected_row() else {
            return;
        };
        let group = row.group();
        if self.rows.groups[group].create_from.is_some() {
            self.mode = Mode::Create {
                group,
                input: String::new(),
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
        let Mode::Create { group, input } = &mut self.mode else {
            return None;
        };
        match key.code {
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

    fn row_matches(&self, row: Row, query: &str) -> bool {
        match row {
            Row::Group(group) => {
                query.is_empty()
                    || self
                        .rows
                        .members(group)
                        .any(|member| self.row_matches(member, query))
            }
            Row::Session { session, .. } => self.sessions[session].matches(query),
            Row::Worktree { worktree, .. } => self.worktrees[worktree].matches(query),
        }
    }

    fn refilter(&mut self) {
        let query = self.query.to_lowercase();
        self.visible = self
            .rows
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| self.row_matches(**row, &query))
            .map(|(index, _)| index)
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

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn app() -> App {
        let sessions = vec![
            PickerSession {
                session: Session::builder()
                    .path("/repos/alpha/feat-login")
                    .branch("feat/login")
                    .prompt("login form")
                    .build(),
                live: true,
            },
            PickerSession {
                session: Session::builder()
                    .path("/repos/alpha/fix-crash")
                    .branch("fix/crash")
                    .prompt("crash on start")
                    .build(),
                live: false,
            },
        ];
        let worktrees = vec![PickerWorktree {
            path: PathBuf::from("/repos/alpha/main"),
            branch: Some("main".to_string()),
            live: false,
        }];
        App::new(
            sessions,
            worktrees,
            &[],
            Some(PathBuf::from("/repos/alpha/main")),
        )
    }

    fn selected_dir(app: &App) -> Option<&str> {
        match app.selected_row()? {
            Row::Session { session, .. } => Some(app.sessions[session].dir_name()),
            Row::Worktree { worktree, .. } => Some(app.worktrees[worktree].dir_name()),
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

    #[test]
    fn q_quits() {
        let mut app = app();
        assert_eq!(app.handle_key(key(KeyCode::Char('q'))), Some(Choice::Quit));
    }
}
