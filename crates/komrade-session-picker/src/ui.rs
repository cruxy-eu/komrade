use crate::app::{Action, App, Mode};
use crate::rows::{
    Directory, PickerPullRequest, PickerPullRequestState, PickerSession, PickerWorktree,
    PickerWorktreeKind, Row,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use std::path::Path;

struct Columns {
    dir: usize,
    branch: usize,
    /// Zero when no row has a pull request.
    pull_request: usize,
    /// The widest size of a row's build directories; zero when no row
    /// has any.
    build: usize,
    status: usize,
}

impl App {
    pub(crate) fn render(&self, frame: &mut Frame) {
        let [main, footer] =
            Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(frame.area());
        let [list, details] =
            Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)])
                .areas(main);

        self.render_list(frame, list);
        self.render_details(frame, details);
        self.render_footer(frame, footer);
        if let Some((label, _)) = self.create_target() {
            self.render_dialog(frame, label);
        }
        match &self.mode {
            Mode::Confirm(action) => self.render_confirm(frame, action),
            Mode::ConfirmAll(actions) => self.render_confirm_all(frame, actions),
            Mode::ConfirmByName { action, typed } => {
                self.render_confirm_by_name(frame, action, typed);
            }
            _ => {}
        }
    }

    fn render_list(&self, frame: &mut Frame, area: Rect) {
        let title = match self.mode {
            Mode::Search => format!(" /{}▏", self.query),
            _ if !self.loaded => " sessions  loading… ".to_string(),
            _ if !self.query.is_empty() => format!(" sessions  /{} ", self.query),
            _ => " sessions ".to_string(),
        };
        let columns = self.columns(area.width.saturating_sub(4) as usize);
        let items: Vec<ListItem> = self
            .visible
            .iter()
            .enumerate()
            .map(|(position, &index)| {
                let line = self.row_line(self.rows.rows[index], &columns);
                if position == self.cursor {
                    ListItem::new(Self::on_highlight(line))
                } else {
                    ListItem::new(line)
                }
            })
            .collect();
        let list = List::new(items)
            .block(Block::default().borders(Borders::ALL).title(title))
            .highlight_style(
                Style::default()
                    .bg(Self::HIGHLIGHT)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("▌ ");
        let mut state = ListState::default()
            .with_offset(self.list_offset.get())
            .with_selected(Some(self.cursor));
        frame.render_stateful_widget(list, area, &mut state);
        self.list_offset.set(state.offset());
    }

    fn columns(&self, width: usize) -> Columns {
        let dir = self
            .rows
            .rows
            .iter()
            .filter(|row| !matches!(row, Row::Group(_)))
            .map(|row| self.label_of(*row).chars().count())
            .max()
            .unwrap_or(8)
            .clamp(8, 36);
        let is_unreachable = |entry: &PickerSession| entry.directory == Directory::Unreachable;
        let status = if self.sessions.iter().any(is_unreachable) {
            Self::UNREACHABLE.len()
        } else {
            8
        };
        let pull_request = self
            .worktrees
            .iter()
            .filter_map(|worktree| worktree.pull_request.as_ref())
            .map(|pull_request| pull_request.number.to_string().len() + 2)
            .max()
            .unwrap_or(0);
        let build = self
            .worktrees
            .iter()
            .filter_map(PickerWorktree::build_size)
            .map(|bytes| Self::size(bytes).chars().count())
            .max()
            .unwrap_or(0);
        let build_column = match build {
            0 => 0,
            build => build + Self::BUILD_GAP.len(),
        };
        let branch = width
            .saturating_sub(2 + dir + 2 + pull_request + build_column + status + 1)
            .max(8);
        Columns {
            dir,
            branch,
            pull_request,
            build,
            status,
        }
    }

    /// The status of a session whose directory cannot be reached: wider than every other.
    const UNREACHABLE: &'static str = "unreachable";
    /// Between the size of a row's build directories and its status.
    const BUILD_GAP: &'static str = "  ";

    /// Build directories that take this much are worth cleaning, so
    /// their size is not dimmed.
    const LARGE_BUILD: u64 = 1 << 30;

    /// The background of the selected row.
    const HIGHLIGHT: Color = Color::DarkGray;

    /// `line` with its dim text lightened, which would vanish on the
    /// selected row's background otherwise.
    fn on_highlight(mut line: Line<'_>) -> Line<'_> {
        for span in &mut line.spans {
            if span.style.fg == Some(Self::HIGHLIGHT) {
                span.style.fg = Some(Color::Gray);
            }
        }
        line
    }

    fn row_line(&self, row: Row, columns: &Columns) -> Line<'_> {
        let label = self.label_of(row);
        let marked = self.is_marked(row);
        match row {
            Row::Group(group) => {
                let group = &self.rows.groups[group];
                Line::from(vec![
                    Span::styled(
                        group.label.clone(),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw("  "),
                    Span::styled(
                        if group.is_tmux || group.is_recent {
                            ""
                        } else {
                            "+ new session"
                        },
                        Self::dim(),
                    ),
                ])
            }
            Row::Session { session, .. } => {
                let entry = &self.sessions[session];
                let status = if entry.directory == Directory::Gone {
                    Span::styled("stale", Style::default().fg(Color::Red))
                } else if entry.live {
                    Span::styled("● live", Style::default().fg(Color::Green))
                } else if entry.directory == Directory::Unreachable {
                    Span::styled(Self::UNREACHABLE, Style::default().fg(Color::Red))
                } else {
                    Span::styled("○ down", Style::default().fg(Color::Yellow))
                };
                Self::entry_line(
                    &label,
                    marked,
                    &entry.session.branch,
                    self.pull_request_at(&entry.session.path),
                    self.build_size_at(&entry.session.path),
                    status,
                    columns,
                )
            }
            Row::Tmux { session, .. } => {
                let entry = &self.tmux_sessions[session];
                let status = if entry.attached {
                    Span::styled("attached", Style::default().fg(Color::Green))
                } else {
                    Span::styled("tmux", Self::dim())
                };
                let windows = match entry.windows.len() {
                    1 => "1 window".to_string(),
                    count => format!("{count} windows"),
                };
                Self::entry_line(&label, marked, &windows, None, None, status, columns)
            }
            Row::Worktree { worktree, .. } => {
                let entry = &self.worktrees[worktree];
                let status = match (entry.live, entry.kind) {
                    (true, _) => Span::styled("● live", Style::default().fg(Color::Green)),
                    (false, PickerWorktreeKind::Linked) => Span::styled("worktree", Self::dim()),
                    (false, PickerWorktreeKind::Clone) => Span::styled("clone", Self::dim()),
                };
                Self::entry_line(
                    &label,
                    marked,
                    entry.branch.as_deref().unwrap_or("detached"),
                    entry.pull_request.as_ref(),
                    entry.build_size(),
                    status,
                    columns,
                )
            }
        }
    }

    fn pull_request_style(pull_request: &PickerPullRequest) -> Style {
        match pull_request.state {
            PickerPullRequestState::Open if pull_request.is_draft => Self::dim(),
            PickerPullRequestState::Open => Style::default().fg(Color::Green),
            PickerPullRequestState::Merged => Style::default().fg(Color::Magenta),
            PickerPullRequestState::Closed => Style::default().fg(Color::Red),
        }
    }

    fn entry_line<'a>(
        dir_name: &str,
        marked: bool,
        branch: &str,
        pull_request: Option<&PickerPullRequest>,
        build: Option<u64>,
        status: Span<'a>,
        columns: &Columns,
    ) -> Line<'a> {
        let dir_name = Self::fit(dir_name, columns.dir);
        let branch = Self::fit(branch, columns.branch);
        let marker = pull_request
            .map(|pull_request| format!("#{}", pull_request.number))
            .unwrap_or_default();
        let marker_style = pull_request
            .map(Self::pull_request_style)
            .unwrap_or_default();
        let build_size = match columns.build {
            0 => String::new(),
            width => format!(
                "{:>width$}{}",
                build.map(Self::size).unwrap_or_default(),
                Self::BUILD_GAP
            ),
        };
        let build_style = match build {
            Some(bytes) if bytes >= Self::LARGE_BUILD => Style::default(),
            _ => Self::dim(),
        };
        Line::from(vec![
            Span::styled(
                if marked { "✓ " } else { "  " },
                Style::default().fg(Color::Yellow),
            ),
            Span::raw(format!("{dir_name:<dw$}  ", dw = columns.dir)),
            Span::styled(format!("{branch:<bw$} ", bw = columns.branch), Self::dim()),
            Span::styled(
                format!("{marker:<pw$}", pw = columns.pull_request),
                marker_style,
            ),
            Span::styled(build_size, build_style),
            Span::styled(
                format!("{:>sw$}", status.content, sw = columns.status),
                status.style,
            ),
        ])
    }

    fn fit(text: &str, width: usize) -> String {
        if text.chars().count() <= width {
            return text.to_string();
        }
        let mut fitted: String = text.chars().take(width.saturating_sub(1)).collect();
        fitted.push('…');
        fitted
    }

    fn render_details(&self, frame: &mut Frame, area: Rect) {
        let lines: Vec<Line> = match self.selected_row() {
            Some(Row::Session { session, .. }) => {
                let entry = &self.sessions[session];
                let state = if entry.directory == Directory::Gone {
                    "stale (worktree gone)"
                } else if entry.live {
                    "live"
                } else if entry.directory == Directory::Unreachable {
                    "unreachable (its disk may be missing)"
                } else {
                    "down (restarts on open)"
                };
                let mut lines = vec![
                    Self::field("path", entry.session.path.display().to_string()),
                    Self::field("branch", entry.session.branch.clone()),
                    Self::field("prompt", entry.session.prompt.clone()),
                    Self::field("tmux", entry.session.terminal().to_string()),
                    Self::field(
                        "created",
                        entry
                            .session
                            .created_at
                            .format("%Y-%m-%d %H:%M")
                            .to_string(),
                    ),
                    Self::field("state", state.to_string()),
                ];
                lines.extend(self.pull_request_lines(&entry.session.path));
                lines.extend(self.build_lines(&entry.session.path));
                lines
            }
            Some(Row::Worktree { worktree, .. }) => {
                let entry = &self.worktrees[worktree];
                let state = if entry.live {
                    "live"
                } else {
                    "no tmux session (enter starts one)"
                };
                let mut lines = vec![
                    Self::field("path", entry.path.display().to_string()),
                    Self::field(
                        "branch",
                        entry
                            .branch
                            .clone()
                            .unwrap_or_else(|| "detached".to_string()),
                    ),
                    Self::field("state", state.to_string()),
                ];
                lines.extend(self.pull_request_lines(&entry.path));
                lines.extend(self.build_lines(&entry.path));
                lines
            }
            Some(Row::Tmux { session, .. }) => {
                let entry = &self.tmux_sessions[session];
                let mut lines = vec![Self::field(
                    "state",
                    if entry.attached {
                        "attached"
                    } else {
                        "detached"
                    }
                    .to_string(),
                )];
                lines.extend(entry.windows.iter().enumerate().map(|(position, window)| {
                    Self::field(
                        if position == 0 { "windows" } else { "" },
                        format!(
                            "{}: {}{}",
                            window.index,
                            window.name,
                            if window.active { " *" } else { "" }
                        ),
                    )
                }));
                let preview = self
                    .preview
                    .as_ref()
                    .filter(|(name, _)| *name == entry.name)
                    .map(|(_, text)| text.as_str())
                    .unwrap_or_default();
                let height = area.height.saturating_sub(lines.len() as u16 + 3) as usize;
                let shown: Vec<&str> = preview.trim_end().lines().collect();
                lines.push(Line::default());
                lines.extend(
                    shown[shown.len().saturating_sub(height)..]
                        .iter()
                        .map(|line| Line::from(Span::styled(line.to_string(), Self::dim()))),
                );
                lines
            }
            Some(Row::Group(group)) => {
                let count = self.rows.members(group).count();
                let group = &self.rows.groups[group];
                if group.is_recent {
                    vec![Self::field("entries", count.to_string())]
                } else {
                    vec![
                        Self::field("path", group.path.display().to_string()),
                        Self::field("entries", count.to_string()),
                        Self::field(
                            "new from",
                            group
                                .create_from
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "no usable worktree".to_string()),
                        ),
                    ]
                }
            }
            None => vec![Line::from("nothing to show")],
        };
        let details = Paragraph::new(lines)
            .block(Block::default().borders(Borders::ALL).title(" details "))
            .wrap(Wrap { trim: false });
        frame.render_widget(details, area);
    }

    /// The pull request of the worktree at `path`; nothing when it has
    /// none or it is not known.
    fn pull_request_lines(&self, path: &Path) -> Vec<Line<'static>> {
        let Some(pull_request) = self.pull_request_at(path) else {
            return Vec::new();
        };
        vec![
            Line::from(vec![
                Span::styled(format!("{:<9}", "pr"), Self::dim()),
                Span::styled(
                    format!("#{} {}", pull_request.number, pull_request.state_label()),
                    Self::pull_request_style(pull_request),
                ),
                Span::styled(format!(" into {}", pull_request.base), Self::dim()),
            ]),
            Self::field("", pull_request.title.clone()),
            Self::field("", pull_request.url.clone()),
        ]
    }

    /// The build directories of the worktree at `path` and their sizes;
    /// nothing when they have not been measured.
    fn build_lines(&self, path: &Path) -> Vec<Line<'static>> {
        let Some(build_dirs) = self.build_dirs_at(path) else {
            return Vec::new();
        };
        if build_dirs.is_empty() {
            return vec![Self::field("build", "no build directories".to_string())];
        }
        let total = build_dirs.iter().map(|dir| dir.bytes).sum();
        let mut lines = vec![Self::field(
            "build",
            format!("{} (x cleans)", Self::size(total)),
        )];
        lines.extend(build_dirs.iter().map(|dir| {
            Self::field(
                "",
                format!("{:>9}  {}", Self::size(dir.bytes), dir.path.display()),
            )
        }));
        lines
    }

    fn field(name: &str, value: String) -> Line<'static> {
        Line::from(vec![
            Span::styled(format!("{name:<9}"), Self::dim()),
            Span::raw(value),
        ])
    }

    fn dim() -> Style {
        Style::default().fg(Color::DarkGray)
    }

    fn render_footer(&self, frame: &mut Frame, area: Rect) {
        let line = if let Some(status) = &self.status {
            Line::from(Span::styled(
                format!(" {status}"),
                Style::default().fg(Color::Red),
            ))
        } else if let Some(notice) = &self.notice {
            Line::from(Span::styled(
                format!(" {notice}"),
                Style::default().fg(Color::Green),
            ))
        } else {
            let hints: &[(&str, &str)] = match self.mode {
                Mode::Normal if self.marked_count() > 0 => &[
                    ("space", "mark"),
                    ("M", "mark merged"),
                    ("x", "clean marked"),
                    ("d", "delete marked"),
                    ("D", "force delete marked"),
                    ("m", "merge marked"),
                    ("esc", "unmark all"),
                ],
                Mode::Normal => &[
                    ("j/k", "move"),
                    ("enter", "open"),
                    ("n", "new session"),
                    ("space", "mark"),
                    ("M", "mark merged"),
                    ("x", "clean"),
                    ("d", "delete"),
                    ("D", "force delete"),
                    ("m", "merge"),
                    ("/", "search"),
                    ("q", "quit"),
                ],
                Mode::Search => &[("type", "filter"), ("enter", "done"), ("esc", "clear")],
                Mode::Create {
                    quit_on_esc: true, ..
                } => &[("enter", "create"), ("esc", "quit")],
                Mode::Create { .. } => &[("enter", "create"), ("esc", "cancel")],
                Mode::Confirm(_) | Mode::ConfirmAll(_) => &[("y", "yes"), ("n", "no")],
                Mode::ConfirmByName { .. } => {
                    &[("type", "its name"), ("enter", "delete"), ("esc", "cancel")]
                }
            };
            let mut spans = Vec::new();
            if self.marked_count() > 0 {
                spans.push(Span::styled(
                    format!(" {} marked ", self.marked_count()),
                    Style::default().fg(Color::Yellow),
                ));
            }
            for (key, action) in hints {
                spans.push(Span::styled(
                    format!(" {key} "),
                    Style::default().add_modifier(Modifier::BOLD),
                ));
                spans.push(Span::styled(format!("{action}  "), Self::dim()));
            }
            Line::from(spans)
        };
        frame.render_widget(Paragraph::new(line), area);
    }

    fn render_dialog(&self, frame: &mut Frame, label: &str) {
        let Mode::Create { input, .. } = &self.mode else {
            return;
        };
        let width = 64.min(frame.area().width.saturating_sub(4));
        let [area] = Layout::horizontal([Constraint::Length(width)])
            .flex(Flex::Center)
            .areas(frame.area());
        let [area] = Layout::vertical([Constraint::Length(5)])
            .flex(Flex::Center)
            .areas(area);

        frame.render_widget(Clear, area);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(format!(" new session in {label} "))
            .border_style(Style::default().fg(Color::Cyan));
        let inner = block.inner(area);
        frame.render_widget(block, area);

        let [prompt_area, hint_area] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(2)]).areas(inner);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" describe> ", Style::default().fg(Color::Cyan)),
                Span::raw(input.clone()),
            ])),
            prompt_area,
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " becomes the branch name and the worktree directory",
                Self::dim(),
            ))),
            hint_area,
        );
        frame.set_cursor_position((
            prompt_area.x + 11 + input.chars().count() as u16,
            prompt_area.y,
        ));
    }

    fn render_confirm(&self, frame: &mut Frame, action: &Action) {
        let name = action.name();
        let (title, lines) = match action {
            Action::Clean { build_dirs, .. } => (
                format!(" delete the build directories of {name}? "),
                Self::clean_lines(build_dirs.as_deref()),
            ),
            Action::DeleteSession {
                session,
                directory,
                force,
            } => {
                let goes = match directory {
                    Directory::Present => {
                        " the worktree, its tmux session and the session entry go"
                    }
                    Directory::Gone => " the session entry goes; the worktree is already gone",
                    Directory::Unreachable => {
                        " the session entry goes; the worktree cannot be reached and stays"
                    }
                };
                let mut lines = vec![
                    Line::from(format!(" {}", session.path.display())),
                    Line::from(format!(" {}", session.branch)),
                    Line::from(Span::styled(goes, Self::dim())),
                    Line::from(Span::styled(" the branch stays", Self::dim())),
                ];
                if *force {
                    lines.push(Self::force_warning());
                }
                (format!(" {} the session {name}? ", action.verb()), lines)
            }
            Action::DeleteWorktree { worktree, force } => {
                let mut lines = vec![
                    Line::from(format!(" {}", worktree.path.display())),
                    Line::from(format!(
                        " {}",
                        worktree.branch.as_deref().unwrap_or("detached")
                    )),
                    Line::from(Span::styled(
                        " the worktree and its tmux session go",
                        Self::dim(),
                    )),
                    Line::from(Span::styled(" the branch stays", Self::dim())),
                ];
                if *force {
                    lines.push(Self::force_warning());
                }
                (format!(" {} the worktree {name}? ", action.verb()), lines)
            }
            Action::DeleteClone { clone } => (
                format!(" {} the clone {name}? ", action.verb()),
                Self::clone_lines(clone),
            ),
            Action::Merge { pull_request, .. } => (
                format!(
                    " merge #{} into {}? ",
                    pull_request.number, pull_request.base
                ),
                vec![
                    Line::from(format!(" {}", pull_request.title)),
                    Line::from(format!(" {}", pull_request.url)),
                    Line::from(Span::styled(
                        " merged on GitHub the way the repository prefers",
                        Self::dim(),
                    )),
                    Line::from(Span::styled(
                        format!(
                            " then local {} is fast-forwarded; the branches stay",
                            pull_request.base
                        ),
                        Self::dim(),
                    )),
                ],
            ),
        };
        self.render_confirm_box(frame, title, lines, action.verb());
    }

    /// Ask about every action on the marked rows at once: what happens to
    /// how many, and to which.
    fn render_confirm_all(&self, frame: &mut Frame, actions: &[Action]) {
        /// More rows than this are counted instead of named.
        const NAMED: usize = 12;
        let Some(first) = actions.first() else {
            return;
        };
        let count = actions.len();
        let title = match first {
            Action::Clean { .. } => {
                format!(" delete the build directories of {count} worktrees? ")
            }
            Action::DeleteSession { .. }
            | Action::DeleteWorktree { .. }
            | Action::DeleteClone { .. } => {
                format!(" {} {count} sessions and worktrees? ", first.verb())
            }
            Action::Merge { .. } => format!(" merge {count} pull requests? "),
        };
        let mut lines: Vec<Line> = actions
            .iter()
            .take(NAMED)
            .map(|action| {
                let what = match action {
                    Action::Clean { build_dirs, .. } => match build_dirs {
                        Some(build_dirs) => {
                            Self::size(build_dirs.iter().map(|build_dir| build_dir.bytes).sum())
                        }
                        None => "not measured".to_string(),
                    },
                    Action::DeleteSession { session, .. } => session.path.display().to_string(),
                    Action::DeleteWorktree { worktree, .. } => worktree.path.display().to_string(),
                    Action::DeleteClone { clone } => clone.path.display().to_string(),
                    Action::Merge { pull_request, .. } => {
                        format!("#{} into {}", pull_request.number, pull_request.base)
                    }
                };
                Line::from(vec![
                    Span::raw(format!(" {}  ", action.name())),
                    Span::styled(what, Self::dim()),
                ])
            })
            .collect();
        if count > NAMED {
            lines.push(Line::from(Span::styled(
                format!(" and {} more", count - NAMED),
                Self::dim(),
            )));
        }
        if matches!(
            first,
            Action::DeleteSession { force: true, .. } | Action::DeleteWorktree { force: true, .. }
        ) {
            lines.push(Self::force_warning());
        }
        self.render_confirm_box(frame, title, lines, first.verb());
    }

    /// Ask for the name of what `action` works on, `typed` so far.
    fn render_confirm_by_name(&self, frame: &mut Frame, action: &Action, typed: &str) {
        let name = action.name();
        let mut lines = match action {
            Action::DeleteClone { clone } => Self::clone_lines(clone),
            _ => Vec::new(),
        };
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::raw(" type "),
            Span::styled(
                name.to_string(),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(" to {} it, esc cancels", action.verb())),
        ]));
        lines.push(Line::from(vec![
            Span::styled(" name> ", Style::default().fg(Color::Red)),
            Span::raw(format!("{typed}▏")),
        ]));
        self.render_box(
            frame,
            format!(" {} the clone {name}? ", action.verb()),
            lines,
        );
    }

    /// What deleting the clone `clone` takes with it.
    fn clone_lines(clone: &PickerWorktree) -> Vec<Line<'static>> {
        vec![
            Line::from(format!(" {}", clone.path.display())),
            Line::from(format!(
                " {}",
                clone.branch.as_deref().unwrap_or("detached")
            )),
            Line::from(Span::styled(
                " a clone, not a worktree: the whole directory goes, .git included,",
                Self::dim(),
            )),
            Line::from(Span::styled(" and its tmux session", Self::dim())),
            Line::from(Span::styled(
                " every branch, stash and unpushed commit in it is lost",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )),
        ]
    }

    /// What a forced deletion says on top of the plain one.
    fn force_warning() -> Line<'static> {
        Line::from(Span::styled(
            " uncommitted changes and unpushed commits are lost",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ))
    }

    /// The dialog asking yes or no: `lines` under `title`, with `verb`
    /// naming what yes does.
    fn render_confirm_box(
        &self,
        frame: &mut Frame,
        title: String,
        mut lines: Vec<Line>,
        verb: &str,
    ) {
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled(" y ", Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(format!("{verb}  "), Self::dim()),
            Span::styled(" n ", Style::default().add_modifier(Modifier::BOLD)),
            Span::styled("cancel", Self::dim()),
        ]));
        self.render_box(frame, title, lines);
    }

    /// A dialog in red: `lines` under `title`.
    fn render_box(&self, frame: &mut Frame, title: String, lines: Vec<Line>) {
        let width = 64.min(frame.area().width.saturating_sub(4));
        let height = (lines.len() as u16 + 2).min(frame.area().height);
        let [area] = Layout::horizontal([Constraint::Length(width)])
            .flex(Flex::Center)
            .areas(frame.area());
        let [area] = Layout::vertical([Constraint::Length(height)])
            .flex(Flex::Center)
            .areas(area);

        frame.render_widget(Clear, area);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(Style::default().fg(Color::Red));
        frame.render_widget(
            Paragraph::new(lines)
                .block(block)
                .wrap(Wrap { trim: false }),
            area,
        );
    }

    fn clean_lines(build_dirs: Option<&[crate::rows::PickerBuildDir]>) -> Vec<Line<'static>> {
        let Some(build_dirs) = build_dirs else {
            return vec![Line::from(Span::styled(
                " every target/ and node_modules/ that git ignores",
                Self::dim(),
            ))];
        };
        let mut lines: Vec<Line> = build_dirs
            .iter()
            .map(|dir| {
                Line::from(format!(
                    " {:>9}  {}",
                    Self::size(dir.bytes),
                    dir.path.display()
                ))
            })
            .collect();
        let total = build_dirs.iter().map(|dir| dir.bytes).sum();
        lines.push(Line::from(Span::styled(
            format!(" {:>9}  in total", Self::size(total)),
            Self::dim(),
        )));
        lines
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use crate::app::App;
    use ratatui::buffer::Buffer;
    use ratatui::style::Color;

    use komrade_session::Session;

    use crate::rows::{
        Directory, PickerBuildDir, PickerData, PickerSession, PickerWorktree, PickerWorktreeKind,
    };

    fn worktree(number: usize, build_dirs: Option<Vec<PickerBuildDir>>) -> PickerWorktree {
        PickerWorktree {
            path: PathBuf::from(format!("/repos/alpha/wt-{number:02}")),
            kind: PickerWorktreeKind::Linked,
            branch: Some("main".to_string()),
            live: false,
            build_dirs,
            pull_request: None,
        }
    }

    fn app_of(worktrees: Vec<PickerWorktree>) -> App {
        let mut app = App::new(None, 0);
        app.set_data(PickerData {
            sessions: Vec::new(),
            worktrees,
            projects: Vec::new(),
            tmux_sessions: Vec::new(),
            recent: Vec::new(),
        });
        app
    }

    fn app_with_worktrees(count: usize) -> App {
        app_of((0..count).map(|number| worktree(number, None)).collect())
    }

    fn build_dir(path: &str, bytes: u64) -> PickerBuildDir {
        PickerBuildDir {
            path: PathBuf::from(path),
            bytes,
        }
    }

    /// The text of the row that shows `dir_name`, and its foreground
    /// colour at the first character of `needle`.
    fn row_of(buffer: &Buffer, dir_name: &str, needle: &str) -> (String, Option<Color>) {
        let y = (0..buffer.area.height)
            .find(|&y| row_text(buffer, y).contains(&format!(" {dir_name} ")))
            .unwrap_or_else(|| panic!("no row shows {dir_name}"));
        let text = row_text(buffer, y);
        let colour = text
            .find(needle)
            .map(|byte| text[..byte].chars().count() as u16)
            .map(|x| buffer[(x, y)].fg);
        (text, colour)
    }

    /// The text of line `y` of the list, without the details beside it.
    fn row_text(buffer: &Buffer, y: u16) -> String {
        let line: String = (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect();
        line.split("││").next().unwrap_or_default().to_string()
    }

    #[test]
    fn a_worktree_row_shows_what_its_build_directories_take() {
        const MEGABYTES: u64 = 1 << 20;
        let mut terminal = Terminal::new(TestBackend::new(100, 12)).unwrap();
        let app = app_of(vec![
            worktree(
                0,
                Some(vec![
                    build_dir("target", 300 * MEGABYTES),
                    build_dir("console/target", 212 * MEGABYTES),
                ]),
            ),
            worktree(1, None),
            worktree(2, Some(Vec::new())),
        ]);
        terminal.draw(|frame| app.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();

        let (measured, _) = row_of(buffer, "wt-00", "512.0 MB");
        assert!(measured.contains("512.0 MB"), "{measured:?}");
        for dir_name in ["wt-01", "wt-02"] {
            let (text, _) = row_of(buffer, dir_name, dir_name);
            assert!(
                ["GB", "MB", "KB", " B "]
                    .iter()
                    .all(|unit| !text.contains(unit)),
                "{text:?}"
            );
        }
    }

    #[test]
    fn large_build_directories_stand_out_and_small_ones_are_dimmed() {
        const SMALL: u64 = 5 << 20;
        let mut terminal = Terminal::new(TestBackend::new(100, 12)).unwrap();
        let app = app_of(vec![
            worktree(0, None),
            worktree(1, Some(vec![build_dir("target", App::LARGE_BUILD)])),
            worktree(2, Some(vec![build_dir("target", SMALL)])),
        ]);
        terminal.draw(|frame| app.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();

        let (large, colour) = row_of(buffer, "wt-01", "1.0 GB");
        assert_ne!(colour, Some(Color::DarkGray), "{large:?}");
        let (small, colour) = row_of(buffer, "wt-02", "5.0 MB");
        assert_eq!(colour, Some(Color::DarkGray), "{small:?}");
    }

    #[test]
    fn a_session_whose_directory_cannot_be_reached_says_so_and_not_that_it_is_stale() {
        let mut terminal = Terminal::new(TestBackend::new(100, 12)).unwrap();
        let mut app = App::new(None, 0);
        app.set_data(PickerData {
            sessions: vec![PickerSession {
                session: Session::builder()
                    .id("a1b2c3d4")
                    .path("/repos/alpha/wt-00")
                    .branch("main")
                    .created_at(Default::default())
                    .build(),
                live: false,
                directory: Directory::Unreachable,
            }],
            worktrees: Vec::new(),
            projects: Vec::new(),
            tmux_sessions: Vec::new(),
            recent: Vec::new(),
        });
        terminal.draw(|frame| app.render(frame)).unwrap();

        let (row, _) = row_of(terminal.backend().buffer(), "wt-00", "wt-00");

        assert!(row.contains("unreachable"), "{row:?}");
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn moving_up_from_the_bottom_moves_the_cursor_and_leaves_the_list_in_place() {
        let mut terminal = Terminal::new(TestBackend::new(100, 12)).unwrap();
        let mut app = app_with_worktrees(40);

        press(&mut app, KeyCode::Char('G'));
        terminal.draw(|frame| app.render(frame)).unwrap();
        let at_the_bottom = app.list_offset.get();
        assert!(at_the_bottom > 0);

        for _ in 0..3 {
            press(&mut app, KeyCode::Char('k'));
            terminal.draw(|frame| app.render(frame)).unwrap();
        }
        assert_eq!(app.list_offset.get(), at_the_bottom);

        for _ in 0..20 {
            press(&mut app, KeyCode::Char('k'));
            terminal.draw(|frame| app.render(frame)).unwrap();
        }
        assert_eq!(app.list_offset.get(), app.cursor);
    }

    #[test]
    fn the_selected_row_shows_its_branch_and_status_on_the_highlight() {
        let mut terminal = Terminal::new(TestBackend::new(100, 12)).unwrap();
        let mut app = app_with_worktrees(3);
        press(&mut app, KeyCode::Char('j'));
        terminal.draw(|frame| app.render(frame)).unwrap();

        let buffer = terminal.backend().buffer();
        let highlighted: Vec<u16> = (0..buffer.area.height)
            .filter(|&y| buffer[(2, y)].bg == App::HIGHLIGHT)
            .collect();
        assert_eq!(highlighted.len(), 1);
        let y = highlighted[0];
        let cells: Vec<_> = (0..buffer.area.width)
            .map(|x| &buffer[(x, y)])
            .filter(|cell| cell.bg == App::HIGHLIGHT)
            .collect();
        let text: String = cells.iter().map(|cell| cell.symbol()).collect();
        assert!(text.contains("main"), "{text:?}");
        assert!(text.contains("worktree"), "{text:?}");
        assert!(
            cells
                .iter()
                .all(|cell| cell.symbol() == " " || cell.fg != App::HIGHLIGHT),
            "text drawn in the highlight's colour: {text:?}"
        );
    }
}
