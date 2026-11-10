use komrade_session::Session;
use std::path::{Path, PathBuf};

/// A session as the picker shows it.
#[derive(Debug, Clone)]
pub struct PickerSession {
    pub session: Session,
    /// Its tmux session is running.
    pub live: bool,
}

impl PickerSession {
    pub(crate) fn dir_name(&self) -> &str {
        self.session.dir_name().unwrap_or("-")
    }

    pub(crate) fn matches(&self, query: &str) -> bool {
        self.dir_name().to_lowercase().contains(query)
            || self.session.branch.to_lowercase().contains(query)
            || self.session.prompt.to_lowercase().contains(query)
    }
}

/// One build directory of a worktree and the disk it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerBuildDir {
    /// Relative to the worktree, e.g. `api/target`.
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerPullRequestState {
    Open,
    Merged,
    Closed,
}

/// The pull request of a worktree's branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerPullRequest {
    pub number: u64,
    pub title: String,
    pub state: PickerPullRequestState,
    pub is_draft: bool,
    /// The branch it merges into.
    pub base: String,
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

/// A worktree. Listed as its session when it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerWorktree {
    pub path: PathBuf,
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    /// A tmux session for it is running.
    pub live: bool,
    /// `None` when they have not been measured.
    pub build_dirs: Option<Vec<PickerBuildDir>>,
    /// `None` when its branch has none, or it is not known.
    pub pull_request: Option<PickerPullRequest>,
}

impl PickerWorktree {
    pub fn dir_name(&self) -> &str {
        self.path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("-")
    }

    pub(crate) fn matches(&self, query: &str) -> bool {
        self.dir_name().to_lowercase().contains(query)
            || self
                .branch
                .as_deref()
                .is_some_and(|b| b.to_lowercase().contains(query))
    }

    fn is_default_branch_dir(&self) -> bool {
        matches!(self.dir_name(), "main" | "master")
    }
}

/// Everything the picker lists, as one consistent read.
#[derive(Debug, Clone, Default)]
pub struct PickerData {
    pub sessions: Vec<PickerSession>,
    /// The worktrees; one that has a session is listed as that session.
    pub worktrees: Vec<PickerWorktree>,
    /// The directories that group worktrees and sessions. One outside every
    /// group is grouped by its parent directory.
    pub groups: Vec<PathBuf>,
}

/// Worktrees listed together: those in one configured group directory, or,
/// outside every group, those sharing a parent directory. New sessions go
/// next to an existing worktree, so this is also the unit a session is
/// created in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub path: PathBuf,
    pub label: String,
    /// The worktree to run `session start` from, if the group has a usable one.
    pub create_from: Option<PathBuf>,
}

impl Group {
    fn new(path: PathBuf) -> Self {
        let label = Self::label(&path);
        Self {
            path,
            label,
            create_from: None,
        }
    }

    fn label(path: &Path) -> String {
        if let Some(home) = dirs::home_dir()
            && let Ok(rest) = path.strip_prefix(&home)
        {
            return format!("~/{}", rest.display());
        }
        path.display().to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Group(usize),
    Session { group: usize, session: usize },
    Worktree { group: usize, worktree: usize },
}

impl Row {
    pub(crate) fn group(self) -> usize {
        match self {
            Row::Group(group) | Row::Session { group, .. } | Row::Worktree { group, .. } => group,
        }
    }
}

/// Groups and the flat list of rows the picker scrolls through: each group's
/// header followed by its worktrees and sessions by directory name.
#[derive(Debug, Clone)]
pub struct Rows {
    pub groups: Vec<Group>,
    pub rows: Vec<Row>,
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

struct GroupBuilder {
    groups: Vec<Group>,
    members: Vec<Vec<(String, Row)>>,
    ranks: Vec<CreateFromRank>,
}

impl GroupBuilder {
    fn new() -> Self {
        Self {
            groups: Vec::new(),
            members: Vec::new(),
            ranks: Vec::new(),
        }
    }

    fn group(&mut self, parent: PathBuf) -> usize {
        if let Some(index) = self.groups.iter().position(|g| g.path == parent) {
            return index;
        }
        self.groups.push(Group::new(parent));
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
    pub fn build(
        sessions: &[PickerSession],
        worktrees: &[PickerWorktree],
        group_dirs: &[PathBuf],
        current_worktree: Option<&Path>,
    ) -> Self {
        let mut builder = GroupBuilder::new();

        let current_group = current_worktree.map(|current| Self::group_path(current, group_dirs));
        if let (Some(parent), Some(current)) = (&current_group, current_worktree) {
            let group = builder.group(parent.clone());
            builder.offer_create_from(group, current, CreateFromRank::Current);
        }

        for (index, worktree) in worktrees.iter().enumerate() {
            if sessions.iter().any(|s| s.session.path == worktree.path) {
                continue;
            }
            let group = builder.group(Self::group_path(&worktree.path, group_dirs));
            builder.members[group].push((
                worktree.dir_name().to_string(),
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
            let group = builder.group(Self::group_path(&entry.session.path, group_dirs));
            builder.members[group].push((
                entry.dir_name().to_string(),
                Row::Session {
                    group,
                    session: index,
                },
            ));
            if !entry.session.is_stale() {
                builder.offer_create_from(group, &entry.session.path, CreateFromRank::LiveSession);
            }
        }

        let GroupBuilder {
            groups,
            mut members,
            ..
        } = builder;

        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by_key(|&group| {
            let is_current = current_group.as_ref() == Some(&groups[group].path);
            (!is_current, groups[group].label.clone())
        });

        let mut rows = Vec::new();
        for group in order {
            rows.push(Row::Group(group));
            let group_members = &mut members[group];
            group_members.sort_by(|a, b| a.0.cmp(&b.0));
            rows.extend(group_members.iter().map(|(_, row)| *row));
        }

        Self { groups, rows }
    }

    /// The deepest group directory containing `path`, or its parent
    /// directory when no group contains it.
    fn group_path(path: &Path, group_dirs: &[PathBuf]) -> PathBuf {
        group_dirs
            .iter()
            .filter(|dir| path != dir.as_path() && path.starts_with(dir))
            .max_by_key(|dir| dir.components().count())
            .cloned()
            .unwrap_or_else(|| path.parent().map(Path::to_path_buf).unwrap_or_default())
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
        PickerSession {
            session: Session::builder().path(path).branch(branch).build(),
            live: false,
        }
    }

    fn worktree(path: &str, branch: &str) -> PickerWorktree {
        PickerWorktree {
            path: PathBuf::from(path),
            branch: Some(branch.to_string()),
            live: false,
            build_dirs: None,
            pull_request: None,
        }
    }

    #[test]
    fn groups_by_parent_directory_with_current_first() {
        let sessions = vec![
            session("/repos/alpha/0.1/feat-a", "feat/a"),
            session("/repos/beta/fix-b", "fix/b"),
            session("/repos/alpha/0.1/feat-c", "feat/c"),
        ];
        let rows = Rows::build(&sessions, &[], &[], Some(Path::new("/repos/beta/main")));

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
        let rows = Rows::build(&sessions, &worktrees, &[], None);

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
        let group_dirs = vec![PathBuf::from("/repos/kp"), PathBuf::from("/repos/kp/0.19")];
        let rows = Rows::build(
            &sessions,
            &worktrees,
            &group_dirs,
            Some(Path::new("/repos/kp/0.19/main")),
        );

        let labels: Vec<&str> = rows.groups.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, vec!["/repos/kp/0.19", "/repos/kp", "/elsewhere"]);
        assert_eq!(
            rows.members(0).collect::<Vec<_>>(),
            vec![
                Row::Session {
                    group: 0,
                    session: 0
                },
                Row::Worktree {
                    group: 0,
                    worktree: 1
                },
            ]
        );
    }

    #[test]
    fn group_without_usable_worktree_cannot_create() {
        let sessions = vec![session("/repos/gone/feat-a", "feat/a")];
        let rows = Rows::build(&sessions, &[], &[], None);
        assert_eq!(rows.groups[0].create_from, None);
    }
}
