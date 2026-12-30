use crate::recent::PickerRecent;
use komrade_review_api::BranchToCheck;
use komrade_sessions_api::{Place, Session, StartedBy, Terminal, TerminalState};
use komrade_workspaces_api::WorkspaceAddress;
use std::path::{Path, PathBuf};

/// A session as the picker shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickerSession {
    pub session: Session,
    /// Its tmux session is running.
    pub live: bool,
    /// Whether its worktree is there.
    pub directory: Directory,
}

/// Whether the directory of a session is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Directory {
    Present,
    /// Its worktree is gone: the session is stale.
    Gone,
    /// It cannot be looked at now, and may be there still: its disk may be missing.
    Unreachable,
}

impl From<Session> for PickerSession {
    fn from(session: Session) -> Self {
        Self {
            live: session.state == TerminalState::Live,
            directory: match session.state {
                TerminalState::Gone => Directory::Gone,
                TerminalState::Unreachable => Directory::Unreachable,
                TerminalState::Live | TerminalState::Down | TerminalState::Unknown => {
                    Directory::Present
                }
            },
            session,
        }
    }
}

/// Whether the worktree at the directory of `session` was made for it, and goes with it. That of a workspace goes with
/// the workspace alone.
pub(crate) fn owns_worktree(session: &Session) -> bool {
    let in_workspace = matches!(session.place, Place::Workspace { .. });
    session.branch.is_some() && !in_workspace
}

/// What the directory at `path` is called.
pub(crate) fn dir_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("-")
}

impl PickerSession {
    pub(crate) fn dir_name(&self) -> &str {
        dir_name(&self.session.directory)
    }
}

/// One build directory of a worktree and the disk it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickerBuildDir {
    /// Relative to the worktree, e.g. `api/target`.
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickerPullRequestState {
    Open,
    Merged,
    Closed,
}

/// The pull request of a worktree's branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickerPullRequest {
    pub number: u64,
    pub title: String,
    pub state: PickerPullRequestState,
    pub is_draft: bool,
    /// The branch it merges into, when that is known.
    pub base: Option<String>,
    /// Its page. Empty while its forge has not said it, as its title is.
    pub url: String,
}

impl PickerPullRequest {
    /// Its state in a word, a draft being its own state while open.
    pub(crate) fn state_label(&self) -> &'static str {
        match self.state {
            PickerPullRequestState::Open if self.is_draft => "draft",
            PickerPullRequestState::Open => "open",
            PickerPullRequestState::Merged => "merged",
            PickerPullRequestState::Closed => "closed",
        }
    }
}

/// What a worktree is on disk, which decides how it may be deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickerWorktreeKind {
    /// A linked worktree: deleting it leaves its repository.
    Linked,
    /// A repository's own clone, `.git` included: deleting it deletes the
    /// repository, so it is only force deleted, after its name is typed.
    Clone,
}

/// A worktree. Listed as its session when it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickerWorktree {
    pub path: PathBuf,
    pub kind: PickerWorktreeKind,
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    /// The workspace that it is of, when somebody made it one or adopted it.
    pub workspace: Option<WorkspaceAddress>,
    /// A tmux session for it is running.
    pub live: bool,
    /// `None` when they have not been measured.
    pub build_dirs: Option<Vec<PickerBuildDir>>,
    /// `None` when its branch has none, or it is not known.
    pub pull_request: Option<PickerPullRequest>,
    /// The branch that a pull request of it is of, as a forge is asked about it.
    pub change: Option<BranchToCheck>,
}

impl PickerWorktree {
    pub(crate) fn dir_name(&self) -> &str {
        dir_name(&self.path)
    }

    /// What its build directories take together; `None` when it has none
    /// or they have not been measured.
    pub(crate) fn build_size(&self) -> Option<u64> {
        let build_dirs = self
            .build_dirs
            .as_deref()
            .filter(|build_dirs| !build_dirs.is_empty())?;
        Some(build_dirs.iter().map(|dir| dir.bytes).sum())
    }

    fn is_default_branch_dir(&self) -> bool {
        matches!(self.dir_name(), "main" | "master")
    }
}

/// A tmux session that is no session of komrade's, nor the shell of a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickerTmuxSession {
    pub name: String,
    /// Whether a tmux client shows it.
    pub attached: bool,
    /// In window order.
    pub windows: Vec<PickerTmuxWindow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickerTmuxWindow {
    pub index: u32,
    pub name: String,
    /// Whether it is the session's current window.
    pub active: bool,
}

/// A project: a directory grouping worktrees, and the names it goes by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickerProject {
    pub path: PathBuf,
    /// Shown instead of its path, such as `gmq` or `cruxy/komrade`.
    pub name: String,
    /// More names it is found by.
    pub aliases: Vec<String>,
}

impl PickerProject {
    /// The deepest of `projects` containing `path`, other than `path`
    /// itself.
    fn containing<'a>(projects: &'a [PickerProject], path: &Path) -> Option<&'a PickerProject> {
        projects
            .iter()
            .filter(|project| path != project.path && path.starts_with(&project.path))
            .max_by_key(|project| project.path.components().count())
    }

    /// What `path`, inside this project, is called under each of the
    /// project's names, its name first: `gmq/main`, `gaslight/main`.
    fn names_of(&self, path: &Path) -> Vec<String> {
        let below = path.strip_prefix(&self.path).unwrap_or(path);
        std::iter::once(&self.name)
            .chain(&self.aliases)
            .map(|name| format!("{name}/{}", below.display()))
            .collect()
    }
}

/// Everything the picker lists, as one consistent read.
#[derive(Debug, Clone, Default)]
pub(crate) struct PickerData {
    pub sessions: Vec<PickerSession>,
    /// The worktrees; one that has a session is listed as that session.
    pub worktrees: Vec<PickerWorktree>,
    /// The projects that group worktrees and sessions. One outside every
    /// project is grouped by its parent directory.
    pub projects: Vec<PickerProject>,
    /// The other tmux sessions, listed last.
    pub tmux_sessions: Vec<PickerTmuxSession>,
    /// What was opened before, most recent first. Those still there are
    /// listed once more on top, as many as the picker was told to.
    pub recent: Vec<PickerRecent>,
    /// Every tmux session that is no session of komrade's, the shells of worktrees among them.
    pub terminals: Vec<Terminal>,
    pub listing: Listing,
}

/// Whether what is listed is everything, as far as the daemon knows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Listing {
    /// The worktrees were not all looked for yet: one that is missing may be there.
    First,
    /// They are looked for again, because the picker was opened: one that is listed may be gone.
    Again,
    #[default]
    Whole,
}

/// The tmux sessions among `terminals` that go on when the directory `gone` goes: komrade ends the shell that it
/// started there, and none that it did not start.
pub(crate) fn left_running(terminals: &[Terminal], gone: &Path) -> Vec<String> {
    terminals
        .iter()
        .filter(|terminal| terminal.directory.starts_with(gone))
        .filter(|terminal| terminal.started_by != StartedBy::Komrade || terminal.directory != gone)
        .map(|terminal| terminal.name.clone())
        .collect()
}

/// The shells among `terminals` that komrade ends with the directory `gone`.
pub(crate) fn ended_with(terminals: &[Terminal], gone: &Path) -> Vec<String> {
    terminals
        .iter()
        .filter(|terminal| terminal.started_by == StartedBy::Komrade && terminal.directory == gone)
        .map(|terminal| terminal.name.clone())
        .collect()
}

/// Worktrees listed together: those in one project, or, outside every
/// project, those sharing a parent directory. New sessions go
/// next to an existing worktree, so this is also the unit a session is
/// created in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Group {
    pub path: PathBuf,
    /// The project's name, or the directory's path outside every project.
    pub label: String,
    /// The project's aliases.
    pub aliases: Vec<String>,
    /// The worktree to run `session start` from, if the group has a usable one.
    pub create_from: Option<PathBuf>,
    /// Whether it holds the tmux sessions komrade did not start, instead
    /// of the worktrees of a directory.
    pub is_tmux: bool,
    /// Whether it holds what was opened last, each listed in its own group
    /// as well.
    pub is_recent: bool,
}

impl Group {
    /// The group of the project at `path`, or of the directory at `path`
    /// when it is no project.
    fn new(path: PathBuf, projects: &[PickerProject], here: &Here) -> Self {
        let project = projects.iter().find(|project| project.path == path);
        Self {
            label: project.map_or_else(|| here.tilde_path(&path), |project| project.name.clone()),
            aliases: project
                .map(|project| project.aliases.clone())
                .unwrap_or_default(),
            path,
            create_from: None,
            is_tmux: false,
            is_recent: false,
        }
    }

    /// The group of the tmux sessions komrade did not start.
    fn tmux() -> Self {
        Self {
            path: PathBuf::from("tmux"),
            label: "tmux sessions".to_string(),
            aliases: Vec::new(),
            create_from: None,
            is_tmux: true,
            is_recent: false,
        }
    }

    /// The group of what was opened last.
    fn recent() -> Self {
        Self {
            path: PathBuf::from("recent"),
            label: "recent".to_string(),
            aliases: Vec::new(),
            create_from: None,
            is_tmux: false,
            is_recent: true,
        }
    }

    /// The directory that it is the group of, which what was opened last and the tmux sessions have none of.
    pub(crate) fn directory(&self) -> Option<PathBuf> {
        (!self.is_recent && !self.is_tmux).then(|| self.path.clone())
    }

    /// What the worktree at `path` is called in this group: its path below
    /// the group's directory, so that the `main` worktrees of several
    /// repositories in one group can be told apart.
    pub(crate) fn member_label(&self, path: &Path) -> String {
        let below = path.strip_prefix(&self.path).unwrap_or(path);
        match below.file_name() {
            Some(_) => below.display().to_string(),
            None => "-".to_string(),
        }
    }
}

/// Where the picker was opened, and by whom.
#[derive(Debug, Clone, Default)]
pub(crate) struct Here {
    pub current_worktree: Option<PathBuf>,
    /// It was listed, and is gone since: nothing starts next to it.
    pub is_current_gone: bool,
    pub home: Option<PathBuf>,
}

impl Here {
    /// `path` with the home directory written as `~`.
    pub(crate) fn tilde_path(&self, path: &Path) -> String {
        match self.home.as_ref().map(|home| path.strip_prefix(home)) {
            Some(Ok(below)) => format!("~/{}", below.display()),
            _ => path.display().to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Row {
    Group(usize),
    Session { group: usize, session: usize },
    Tmux { group: usize, session: usize },
    Worktree { group: usize, worktree: usize },
}

impl Row {
    pub(crate) fn group(self) -> usize {
        match self {
            Row::Group(group)
            | Row::Session { group, .. }
            | Row::Tmux { group, .. }
            | Row::Worktree { group, .. } => group,
        }
    }
}

/// Groups and the flat list of rows the picker scrolls through: each group's
/// header followed by its worktrees and sessions by their path below it.
/// What was opened last comes first, in a group of its own.
#[derive(Debug, Clone)]
pub(crate) struct Rows {
    pub groups: Vec<Group>,
    pub rows: Vec<Row>,
    projects: Vec<PickerProject>,
    here: Here,
}

/// Which worktree a group starts new sessions from, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CreateFromRank {
    Current,
    DefaultBranchWorktree,
    Worktree,
    LiveSession,
    None,
}

struct GroupBuilder<'a> {
    here: &'a Here,
    groups: Vec<Group>,
    members: Vec<Vec<(String, Row)>>,
    ranks: Vec<CreateFromRank>,
}

impl<'a> GroupBuilder<'a> {
    fn new(here: &'a Here) -> Self {
        Self {
            here,
            groups: Vec::new(),
            members: Vec::new(),
            ranks: Vec::new(),
        }
    }

    fn group(&mut self, path: PathBuf, projects: &[PickerProject]) -> usize {
        if let Some(index) = self.groups.iter().position(|g| g.path == path) {
            return index;
        }
        self.groups.push(Group::new(path, projects, self.here));
        self.members.push(Vec::new());
        self.ranks.push(CreateFromRank::None);
        self.groups.len() - 1
    }

    fn offer_create_from(&mut self, group: usize, path: &Path, rank: CreateFromRank) {
        if rank < self.ranks[group] {
            self.ranks[group] = rank;
            self.groups[group].create_from = Some(path.to_path_buf());
        }
    }
}

impl Rows {
    pub(crate) fn build(
        sessions: &[PickerSession],
        worktrees: &[PickerWorktree],
        projects: &[PickerProject],
        tmux_sessions: &[PickerTmuxSession],
        recent: &[PickerRecent],
        recent_count: usize,
        here: &Here,
    ) -> Self {
        let mut builder = GroupBuilder::new(here);
        let current_worktree = here.current_worktree.as_deref();

        let current_group = current_worktree.map(|current| Self::group_path(current, projects));
        if let (Some(parent), Some(current)) = (&current_group, current_worktree) {
            let group = builder.group(parent.clone(), projects);
            if !here.is_current_gone {
                builder.offer_create_from(group, current, CreateFromRank::Current);
            }
        }

        for (index, worktree) in worktrees.iter().enumerate() {
            if sessions
                .iter()
                .any(|s| s.session.directory == worktree.path)
            {
                continue;
            }
            let group = builder.group(Self::group_path(&worktree.path, projects), projects);
            builder.members[group].push((
                builder.groups[group].member_label(&worktree.path),
                Row::Worktree {
                    group,
                    worktree: index,
                },
            ));
            let rank = if worktree.is_default_branch_dir() {
                CreateFromRank::DefaultBranchWorktree
            } else {
                CreateFromRank::Worktree
            };
            builder.offer_create_from(group, &worktree.path, rank);
        }

        for (index, entry) in sessions.iter().enumerate() {
            let group = builder.group(
                Self::group_path(&entry.session.directory, projects),
                projects,
            );
            builder.members[group].push((
                builder.groups[group].member_label(&entry.session.directory),
                Row::Session {
                    group,
                    session: index,
                },
            ));
            if entry.directory == Directory::Present {
                builder.offer_create_from(
                    group,
                    &entry.session.directory,
                    CreateFromRank::LiveSession,
                );
            }
        }

        let GroupBuilder {
            mut groups,
            mut members,
            ..
        } = builder;

        if !tmux_sessions.is_empty() {
            let group = groups.len();
            groups.push(Group::tmux());
            members.push(
                tmux_sessions
                    .iter()
                    .enumerate()
                    .map(|(session, entry)| (entry.name.clone(), Row::Tmux { group, session }))
                    .collect(),
            );
        }

        let group = groups.len();
        let recent_rows: Vec<(String, Row)> = recent
            .iter()
            .filter_map(|entry| match entry {
                PickerRecent::Worktree(path) => sessions
                    .iter()
                    .position(|s| s.session.directory == *path)
                    .map(|session| Row::Session { group, session })
                    .or_else(|| {
                        worktrees
                            .iter()
                            .position(|w| w.path == *path)
                            .map(|worktree| Row::Worktree { group, worktree })
                    }),
                PickerRecent::Tmux(name) => tmux_sessions
                    .iter()
                    .position(|s| s.name == *name)
                    .map(|session| Row::Tmux { group, session }),
            })
            .take(recent_count)
            .map(|row| (String::new(), row))
            .collect();
        if !recent_rows.is_empty() {
            groups.push(Group::recent());
            members.push(recent_rows);
        }

        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by_key(|&group| {
            let is_current = current_group.as_ref() == Some(&groups[group].path);
            (
                !groups[group].is_recent,
                !is_current,
                groups[group].is_tmux,
                groups[group].label.clone(),
            )
        });

        let mut rows = Vec::new();
        for group in order {
            rows.push(Row::Group(group));
            let group_members = &mut members[group];
            // What was opened last stays in that order.
            if !groups[group].is_recent {
                group_members.sort_by(|a, b| a.0.cmp(&b.0));
            }
            rows.extend(group_members.iter().map(|(_, row)| *row));
        }

        Self {
            groups,
            rows,
            projects: projects.to_vec(),
            here: here.clone(),
        }
    }

    /// The directory of the deepest project containing `path`, or its
    /// parent directory when no project contains it.
    fn group_path(path: &Path, projects: &[PickerProject]) -> PathBuf {
        PickerProject::containing(projects, path)
            .map(|project| project.path.clone())
            .unwrap_or_else(|| path.parent().map(Path::to_path_buf).unwrap_or_default())
    }

    /// The group of the project at `dir`, or of the worktrees right below it.
    pub(crate) fn group_at(&self, dir: &Path) -> Option<&Group> {
        self.groups
            .iter()
            .find(|group| !group.is_recent && !group.is_tmux && group.path == dir)
    }

    /// The group that the worktree at `path` is, or would be, listed in.
    pub(crate) fn group_of(&self, path: &Path) -> Option<&Group> {
        self.group_at(&Self::group_path(path, &self.projects))
    }

    /// What `path` is called under each name of the project containing
    /// it, its name first; nothing outside every project.
    pub(crate) fn names_of(&self, path: &Path) -> Vec<String> {
        PickerProject::containing(&self.projects, path)
            .map(|project| project.names_of(path))
            .unwrap_or_default()
    }

    /// What `path` is called on its own, outside its group: after the
    /// project containing it, such as `gmq/main`, or its whole path.
    pub(crate) fn path_label(&self, path: &Path) -> String {
        self.names_of(path)
            .into_iter()
            .next()
            .unwrap_or_else(|| self.here.tilde_path(path))
    }

    pub(crate) fn members(&self, group: usize) -> impl Iterator<Item = Row> + '_ {
        self.rows
            .iter()
            .copied()
            .filter(move |row| !matches!(row, Row::Group(_)) && row.group() == group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(path: &str, branch: &str) -> PickerSession {
        PickerSession::from(Session {
            id: path.into(),
            place: Place::Free,
            name: branch.to_string(),
            terminal: branch.to_string(),
            state: TerminalState::Down,
            directory: PathBuf::from(path),
            branch: Some(branch.to_string()),
            prompt: None,
            started_at: Default::default(),
            agent: None,
            conversation: None,
            role: komrade_sessions_api::SessionRole::Other,
        })
    }

    fn worktree(path: &str, branch: &str) -> PickerWorktree {
        PickerWorktree {
            path: PathBuf::from(path),
            kind: PickerWorktreeKind::Linked,
            branch: Some(branch.to_string()),
            workspace: None,
            live: false,
            build_dirs: None,
            pull_request: None,
            change: None,
        }
    }

    fn at(current_worktree: &str) -> Here {
        Here {
            current_worktree: Some(PathBuf::from(current_worktree)),
            is_current_gone: false,
            home: None,
        }
    }

    fn project(path: &str, name: &str) -> PickerProject {
        PickerProject {
            path: PathBuf::from(path),
            name: name.to_string(),
            aliases: Vec::new(),
        }
    }

    #[test]
    fn a_project_is_shown_and_found_by_its_names() {
        let worktrees = vec![worktree("/work/acme/webshop/main", "main")];
        let projects = vec![PickerProject {
            aliases: vec!["store".to_string()],
            ..project("/work/acme/webshop", "shop")
        }];
        let rows = Rows::build(&[], &worktrees, &projects, &[], &[], 0, &Here::default());

        assert_eq!(rows.groups[0].label, "shop");
        assert_eq!(rows.groups[0].aliases, vec!["store"]);
        let main = Path::new("/work/acme/webshop/main");
        assert_eq!(rows.path_label(main), "shop/main");
        assert_eq!(rows.names_of(main), vec!["shop/main", "store/main"]);
        assert!(rows.names_of(Path::new("/elsewhere/main")).is_empty());
    }

    #[test]
    fn groups_by_parent_directory_with_current_first() {
        let sessions = vec![
            session("/repos/alpha/0.1/feat-a", "feat/a"),
            session("/repos/beta/fix-b", "fix/b"),
            session("/repos/alpha/0.1/feat-c", "feat/c"),
        ];
        let rows = Rows::build(&sessions, &[], &[], &[], &[], 0, &at("/repos/beta/main"));

        let labels: Vec<&str> = rows.groups.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, vec!["/repos/beta", "/repos/alpha/0.1"]);
        assert_eq!(
            rows.groups[0].create_from.as_deref(),
            Some(Path::new("/repos/beta/main"))
        );
        assert_eq!(
            rows.rows,
            vec![
                Row::Group(0),
                Row::Session {
                    group: 0,
                    session: 1
                },
                Row::Group(1),
                Row::Session {
                    group: 1,
                    session: 0
                },
                Row::Session {
                    group: 1,
                    session: 2
                },
            ]
        );
    }

    #[test]
    fn worktrees_join_their_group_and_sessions_win_over_the_same_path() {
        let sessions = vec![session("/repos/alpha/feat-a", "feat/a")];
        let worktrees = vec![
            worktree("/repos/alpha/main", "main"),
            worktree("/repos/alpha/feat-a", "feat/a"),
        ];
        let rows = Rows::build(&sessions, &worktrees, &[], &[], &[], 0, &Here::default());

        assert_eq!(
            rows.rows,
            vec![
                Row::Group(0),
                Row::Session {
                    group: 0,
                    session: 0
                },
                Row::Worktree {
                    group: 0,
                    worktree: 0
                },
            ]
        );
        assert_eq!(
            rows.groups[0].create_from.as_deref(),
            Some(Path::new("/repos/alpha/main"))
        );
    }

    #[test]
    fn a_group_directory_wins_over_the_parent_directory() {
        let sessions = vec![session("/repos/kp/0.19/nested/feat-a", "feat/a")];
        let worktrees = vec![
            worktree("/repos/kp/main", "main"),
            worktree("/repos/kp/0.19/main", "main"),
            worktree("/elsewhere/tool", "main"),
        ];
        let projects = vec![
            project("/repos/kp", "kp"),
            project("/repos/kp/0.19", "kp/0.19"),
        ];
        let rows = Rows::build(
            &sessions,
            &worktrees,
            &projects,
            &[],
            &[],
            0,
            &at("/repos/kp/0.19/main"),
        );

        let labels: Vec<&str> = rows.groups.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, vec!["kp/0.19", "kp", "/elsewhere"]);
        assert_eq!(
            rows.members(0).collect::<Vec<_>>(),
            vec![
                Row::Worktree {
                    group: 0,
                    worktree: 1
                },
                Row::Session {
                    group: 0,
                    session: 0
                },
            ]
        );
    }

    #[test]
    fn tmux_sessions_are_listed_last_in_their_own_group() {
        let sessions = vec![session("/repos/zeta/feat-a", "feat/a")];
        let tmux = |name: &str| PickerTmuxSession {
            name: name.to_string(),
            attached: false,
            windows: Vec::new(),
        };
        let rows = Rows::build(
            &sessions,
            &[],
            &[],
            &[tmux("work"), tmux("notes")],
            &[],
            0,
            &Here::default(),
        );

        assert_eq!(
            rows.rows,
            vec![
                Row::Group(0),
                Row::Session {
                    group: 0,
                    session: 0
                },
                Row::Group(1),
                Row::Tmux {
                    group: 1,
                    session: 1
                },
                Row::Tmux {
                    group: 1,
                    session: 0
                },
            ]
        );
        assert_eq!(rows.groups[1].label, "tmux sessions");
        assert_eq!(rows.groups[1].create_from, None);
    }

    #[test]
    fn group_without_usable_worktree_cannot_create() {
        let sessions = vec![PickerSession {
            directory: Directory::Gone,
            ..session("/repos/gone/feat-a", "feat/a")
        }];
        let rows = Rows::build(&sessions, &[], &[], &[], &[], 0, &Here::default());
        assert_eq!(rows.groups[0].create_from, None);
    }

    #[test]
    fn what_was_opened_last_is_listed_first_and_in_its_group() {
        let sessions = vec![session("/repos/alpha/feat-a", "feat/a")];
        let worktrees = vec![
            worktree("/repos/alpha/main", "main"),
            worktree("/repos/beta/main", "main"),
        ];
        let tmux = vec![PickerTmuxSession {
            name: "notes".to_string(),
            attached: false,
            windows: Vec::new(),
        }];
        let recent = vec![
            PickerRecent::Worktree(PathBuf::from("/repos/beta/main")),
            PickerRecent::Worktree(PathBuf::from("/repos/gone/main")),
            PickerRecent::Tmux("notes".to_string()),
            PickerRecent::Worktree(PathBuf::from("/repos/alpha/feat-a")),
            PickerRecent::Worktree(PathBuf::from("/repos/alpha/main")),
        ];
        let rows = Rows::build(
            &sessions,
            &worktrees,
            &[],
            &tmux,
            &recent,
            3,
            &Here::default(),
        );

        let group = rows.groups.len() - 1;
        assert!(rows.groups[group].is_recent);
        assert_eq!(
            rows.rows[..4],
            [
                Row::Group(group),
                Row::Worktree { group, worktree: 1 },
                Row::Tmux { group, session: 0 },
                Row::Session { group, session: 0 },
            ]
        );
        assert_eq!(rows.rows.len(), 4 + 7);
        assert_eq!(
            rows.path_label(Path::new("/repos/beta/main")),
            "/repos/beta/main"
        );
    }

    #[test]
    fn nothing_opened_before_means_no_group_for_it() {
        let worktrees = vec![worktree("/repos/alpha/main", "main")];
        let recent = vec![PickerRecent::Worktree(PathBuf::from("/repos/gone/main"))];
        let rows = Rows::build(&[], &worktrees, &[], &[], &recent, 5, &Here::default());
        assert!(rows.groups.iter().all(|group| !group.is_recent));
    }
}
