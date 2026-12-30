//! What the daemon says of the machine, as the picker lists it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use komrade_control_api::StreamMessage;
use komrade_fleet_api::{Directory, DirectoryChange};
use komrade_review_api::{Attachment, BranchToCheck, Inbox, InboxChange, Row, UnmergedState};
use komrade_sessions_api::{SessionList, SessionListChange, Terminal};
use komrade_workspaces_api::{
    BuildDirectoriesIn, BuildSizeChange, BuildSizes, Contents, Tree, TreeChange, TreeSearch,
    WorkspaceAddress, Worktree, WorktreeKind,
};

use crate::recent::PickerRecent;
use crate::rows::{
    Listing, PickerBuildDir, PickerData, PickerProject, PickerPullRequest, PickerPullRequestState,
    PickerSession, PickerTmuxSession, PickerTmuxWindow, PickerWorktree, PickerWorktreeKind,
    left_running,
};

/// A live state of the daemon that the picker follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Followed {
    /// The projects, with their aliases and their directories.
    Fleet,
    /// The worktrees.
    Tree,
    /// The sessions, and the other tmux sessions.
    Sessions,
    /// The pull requests.
    Inbox,
}

/// One live state, as far as it is known.
#[derive(Debug)]
struct Said<S> {
    /// It stays when the stream breaks.
    state: Option<S>,
    /// Why it is not followed now.
    refused: Option<String>,
}

impl<S> Default for Said<S> {
    fn default() -> Self {
        Self {
            state: None,
            refused: None,
        }
    }
}

impl<S> Said<S> {
    fn take<C>(&mut self, message: StreamMessage<S, C>, apply: impl FnOnce(&mut S, C)) {
        self.refused = None;
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.state = Some(snapshot.state);
            }
            StreamMessage::Change(change) => {
                if let Some(state) = &mut self.state {
                    apply(state, change.change);
                }
            }
        }
    }

    fn is_answered(&self) -> bool {
        self.state.is_some() || self.refused.is_some()
    }

    /// Why nothing of it is known, when that is so.
    fn missing(&self) -> Option<&str> {
        match self.state {
            Some(_) => None,
            None => self.refused.as_deref(),
        }
    }
}

/// Everything that the daemon said.
#[derive(Debug, Default)]
pub(crate) struct Live {
    fleet: Said<Directory>,
    tree: Said<Tree>,
    sessions: Said<SessionList>,
    inbox: Said<Inbox>,
    /// What the build directories take, by where they were asked for.
    sizes: Vec<(BuildDirectoriesIn, BuildSizes)>,
}

impl Live {
    pub(crate) fn fleet(&mut self, message: StreamMessage<Directory, DirectoryChange>) {
        self.fleet.take(message, Directory::apply);
    }

    pub(crate) fn tree(&mut self, message: StreamMessage<Tree, TreeChange>) {
        self.tree.take(message, Tree::apply);
    }

    pub(crate) fn sessions(&mut self, message: StreamMessage<SessionList, SessionListChange>) {
        self.sessions.take(message, SessionList::apply);
    }

    pub(crate) fn inbox(&mut self, message: StreamMessage<Inbox, InboxChange>) {
        self.inbox.take(message, Inbox::apply);
    }

    pub(crate) fn sizes(
        &mut self,
        of: BuildDirectoriesIn,
        message: StreamMessage<BuildSizes, BuildSizeChange>,
    ) {
        let at = match self.sizes.iter().position(|(held, _)| *held == of) {
            Some(at) => at,
            None => {
                self.sizes.push((of, BuildSizes::default()));
                self.sizes.len() - 1
            }
        };
        let sizes = &mut self.sizes[at].1;
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                *sizes = snapshot.state;
            }
            StreamMessage::Change(change) => sizes.apply(change.change),
        }
    }

    pub(crate) fn refused(&mut self, what: Followed, reason: String) {
        let refused = match what {
            Followed::Fleet => &mut self.fleet.refused,
            Followed::Tree => &mut self.tree.refused,
            Followed::Sessions => &mut self.sessions.refused,
            Followed::Inbox => &mut self.inbox.refused,
        };
        *refused = Some(reason);
    }

    /// Why there is nothing to list: the daemon said neither which sessions nor which worktrees there are.
    pub(crate) fn no_daemon(&self) -> Option<&str> {
        let sessions = self.sessions.missing()?;
        self.tree.missing().map(|_| sessions)
    }

    /// Why something that is listed may be old, or missing.
    pub(crate) fn trouble(&self) -> Option<&str> {
        [
            &self.sessions.refused,
            &self.tree.refused,
            &self.fleet.refused,
            &self.inbox.refused,
        ]
        .into_iter()
        .find_map(|refused| refused.as_deref())
    }

    /// Which build directories there are to follow: those of each project, and those of the worktrees in none.
    pub(crate) fn to_measure(&self) -> Vec<BuildDirectoriesIn> {
        let Some(tree) = &self.tree.state else {
            return Vec::new();
        };
        let projects = tree.projects.iter();
        let projects = projects.map(|project| Some(project.name.clone()));
        projects
            .chain([None])
            .map(|project| BuildDirectoriesIn { project })
            .collect()
    }

    /// The tmux sessions that run on in the directory `gone`, which komrade does not end.
    pub(crate) fn left_running_in(&self, gone: &Path) -> Vec<String> {
        let list = self.sessions.state.as_ref();
        list.map_or_else(Vec::new, |list| left_running(&list.terminals, gone))
    }

    /// Whether the worktrees that are known are all there are.
    fn listing(&self) -> Listing {
        match self.tree.state.as_ref().map(|tree| tree.search) {
            None | Some(TreeSearch::First) => Listing::First,
            Some(TreeSearch::Again) => Listing::Again,
            Some(TreeSearch::Done) => Listing::Whole,
        }
    }

    /// What there is to list, or nothing while the first answers are not there. The rows of the worktrees may be those
    /// that were known before, or not all: its [`Listing`] says so.
    pub(crate) fn data(&self, recent: &[PickerRecent]) -> Option<PickerData> {
        let answered =
            self.fleet.is_answered() && self.tree.is_answered() && self.sessions.is_answered();
        if !answered || self.no_daemon().is_some() {
            return None;
        }
        let list = self.sessions.state.clone().unwrap_or_default();
        let mut sessions = list.sessions;
        sessions.sort_by_key(|session| std::cmp::Reverse(session.started_at));
        let sessions: Vec<PickerSession> = sessions.into_iter().map(PickerSession::from).collect();

        let mut found = Vec::new();
        let mut projects = self.projects();
        for project in self.tree.state.iter().flat_map(|tree| &tree.projects) {
            worktrees_in(&project.contents, &mut found);
        }
        for outside in self.tree.state.iter().flat_map(|tree| &tree.outside) {
            found.push((&outside.worktree, None));
            if let Some(project) = &outside.configured_project
                && !projects.iter().any(|held| held.path == project.directory)
            {
                projects.push(PickerProject {
                    path: project.directory.clone(),
                    name: project.name.clone(),
                    aliases: project.aliases.clone(),
                });
            }
        }

        let pull_requests = self.pull_requests();
        let worktrees: Vec<PickerWorktree> = found
            .into_iter()
            .map(|(worktree, workspace)| {
                let row = pull_requests.get(&worktree.path);
                PickerWorktree {
                    path: worktree.path.clone(),
                    kind: match worktree.kind {
                        WorktreeKind::Clone => PickerWorktreeKind::Clone,
                        WorktreeKind::Linked => PickerWorktreeKind::Linked,
                    },
                    branch: worktree.branch.as_ref().map(ToString::to_string),
                    workspace: workspace.cloned(),
                    live: list
                        .terminals
                        .iter()
                        .any(|terminal| terminal.directory == worktree.path),
                    build_dirs: self.build_dirs_of(&worktree.path),
                    pull_request: row.and_then(|row| row.pull_request.clone()),
                    change: row.and_then(|row| row.change.clone()),
                }
            })
            .collect();
        let tmux_sessions = other_terminals(&list.terminals, &sessions, &worktrees);
        Some(PickerData {
            sessions,
            worktrees,
            projects,
            tmux_sessions,
            recent: recent.to_vec(),
            terminals: list.terminals,
            listing: self.listing(),
        })
    }

    /// The projects with a directory on this machine: each groups its worktrees.
    fn projects(&self) -> Vec<PickerProject> {
        let projects = self.fleet.state.iter().flat_map(|fleet| &fleet.projects);
        projects
            .filter_map(|project| {
                Some(PickerProject {
                    path: project.directory.clone()?,
                    name: project.name.to_string(),
                    aliases: project.aliases.iter().map(ToString::to_string).collect(),
                })
            })
            .collect()
    }

    fn build_dirs_of(&self, worktree: &Path) -> Option<Vec<PickerBuildDir>> {
        let sizes = self.sizes.iter().flat_map(|(_, sizes)| &sizes.worktrees);
        let size = sizes.into_iter().find(|size| size.path == worktree)?;
        let directories = size.directories.iter();
        Some(
            directories
                .map(|directory| PickerBuildDir {
                    path: directory.path.clone(),
                    bytes: directory.bytes,
                })
                .collect(),
        )
    }

    fn pull_requests(&self) -> BTreeMap<PathBuf, OfRow> {
        let mut found = BTreeMap::new();
        for group in self.inbox.state.iter().flat_map(|inbox| &inbox.groups) {
            for row in &group.rows {
                pull_requests_under(row, &mut found);
            }
        }
        found
    }
}

/// What the inbox says of the worktree of a row.
#[derive(Debug, Clone)]
struct OfRow {
    change: Option<BranchToCheck>,
    pull_request: Option<PickerPullRequest>,
}

fn worktrees_in<'a>(
    contents: &'a Contents,
    found: &mut Vec<(&'a Worktree, Option<&'a WorkspaceAddress>)>,
) {
    for workspace in &contents.workspaces {
        let worktrees = workspace.worktrees.iter();
        found.extend(worktrees.map(|worktree| (worktree, Some(&workspace.address))));
    }
    let discovered = contents.discovered.iter();
    found.extend(discovered.map(|discovered| (&discovered.worktree, None)));
    for folder in &contents.folders {
        worktrees_in(&folder.contents, found);
    }
}

fn pull_requests_under(row: &Row, found: &mut BTreeMap<PathBuf, OfRow>) {
    let mut change = None;
    let mut base = None;
    for attachment in &row.attachments {
        if let Attachment::Branch {
            repository,
            branch,
            base: compared_with,
        } = attachment
        {
            change = Some(BranchToCheck {
                repository: repository.clone(),
                branch: branch.clone(),
            });
            base = compared_with.clone();
        }
    }
    let pull_request = row
        .attachments
        .iter()
        .find_map(|attachment| pull_request_of(attachment, base.clone()));
    for attachment in &row.attachments {
        if let Attachment::Worktree { path } = attachment {
            let of_row = OfRow {
                change: change.clone(),
                pull_request: pull_request.clone(),
            };
            found.insert(PathBuf::from(path), of_row);
        }
    }
    for child in &row.children {
        pull_requests_under(child, found);
    }
}

/// What `attachment` says of a pull request. `base` is what the branch of the row is compared with.
fn pull_request_of(attachment: &Attachment, base: Option<String>) -> Option<PickerPullRequest> {
    match attachment {
        Attachment::PullRequest(open) => Some(PickerPullRequest {
            number: open.number,
            title: open.title.clone(),
            state: PickerPullRequestState::Open,
            is_draft: open.draft,
            base,
            url: open.url.clone(),
        }),
        Attachment::MergedPullRequest {
            number, details, ..
        } => Some(PickerPullRequest {
            number: *number,
            title: details
                .as_ref()
                .map(|it| it.title.clone())
                .unwrap_or_default(),
            state: PickerPullRequestState::Merged,
            is_draft: false,
            base: details.as_ref().map(|it| it.base.clone()),
            url: details
                .as_ref()
                .map(|it| it.url.clone())
                .unwrap_or_default(),
        }),
        Attachment::UnmergedPullRequest {
            number,
            state,
            title,
            base,
            url,
            ..
        } => Some(PickerPullRequest {
            number: *number,
            title: title.clone(),
            state: match state {
                UnmergedState::Open | UnmergedState::Draft => PickerPullRequestState::Open,
                UnmergedState::Closed => PickerPullRequestState::Closed,
            },
            is_draft: *state == UnmergedState::Draft,
            base: Some(base.clone()),
            url: url.clone(),
        }),
        Attachment::Session { .. }
        | Attachment::Worktree { .. }
        | Attachment::Branch { .. }
        | Attachment::Stack { .. }
        | Attachment::Unknown => None,
    }
}

/// The tmux sessions to list on their own. The shell of a worktree that is listed without a session is that row, which
/// opens it.
fn other_terminals(
    terminals: &[Terminal],
    sessions: &[PickerSession],
    worktrees: &[PickerWorktree],
) -> Vec<PickerTmuxSession> {
    let is_a_row = |terminal: &Terminal| {
        let directory = &terminal.directory;
        terminal.is_shell
            && worktrees.iter().any(|it| it.path == *directory)
            && !sessions.iter().any(|it| it.session.directory == *directory)
    };
    terminals
        .iter()
        .filter(|terminal| !is_a_row(terminal))
        .map(|terminal| PickerTmuxSession {
            name: terminal.name.clone(),
            attached: terminal.attached,
            windows: terminal
                .windows
                .iter()
                .map(|window| PickerTmuxWindow {
                    index: window.index,
                    name: window.name.clone(),
                    active: window.active,
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use komrade_control_api::{Revision, RunId, Snapshot};
    use komrade_review_api::{CheckoutAt, Group};
    use komrade_sessions_api::{Place, Session, StartedBy, TerminalState, Window};
    use komrade_workspaces_api::{
        BuildDirectory, BuildSize, Discovered, InConfiguredProject, OutsideWorktree, ProjectStatus,
        ProjectTree,
    };

    use super::*;
    use crate::rows::{Here, Row as ListRow, Rows};

    pub(crate) fn snapshot<S, C>(state: S) -> StreamMessage<S, C> {
        StreamMessage::Snapshot(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state,
        })
    }

    pub(crate) fn session_at(directory: &str) -> Session {
        Session {
            id: directory.into(),
            place: Place::Free,
            name: "login".to_owned(),
            terminal: "login".to_owned(),
            state: TerminalState::Live,
            directory: directory.into(),
            branch: Some("login".to_owned()),
            prompt: None,
            started_at: Default::default(),
            agent: None,
            conversation: None,
            role: komrade_sessions_api::SessionRole::Other,
        }
    }

    pub(crate) fn worktree(path: &str) -> Worktree {
        Worktree {
            path: path.into(),
            kind: WorktreeKind::Linked,
            repository: None,
            branch: Some("login".parse().unwrap()),
        }
    }

    pub(crate) fn terminal(name: &str, directory: &str, started_by: StartedBy) -> Terminal {
        Terminal {
            name: name.to_owned(),
            place: Place::Free,
            directory: directory.into(),
            started_by,
            is_shell: false,
            attached: false,
            windows: vec![Window {
                index: 0,
                name: "vim".to_owned(),
                active: true,
            }],
        }
    }

    /// A tree with these worktrees outside every project, in the configured project `gmq`.
    pub(crate) fn outside(paths: &[&str]) -> Tree {
        Tree {
            projects: Vec::new(),
            outside: paths
                .iter()
                .map(|path| OutsideWorktree {
                    worktree: worktree(path),
                    configured_project: Some(InConfiguredProject {
                        name: "gmq".to_owned(),
                        aliases: vec!["g".to_owned()],
                        directory: "/git/gmq".into(),
                    }),
                })
                .collect(),
            ..Tree::default()
        }
    }

    fn row(path: &str, attachments: Vec<Attachment>) -> Row {
        let mut attachments = attachments;
        attachments.push(Attachment::Worktree {
            path: path.to_owned(),
        });
        attachments.push(Attachment::Branch {
            repository: "github.com/acme/gmq".parse().unwrap(),
            branch: "login".to_owned(),
            base: Some("main".to_owned()),
        });
        let mut row: Row = bare_row(path);
        row.attachments = attachments;
        row
    }

    fn bare_row(id: &str) -> Row {
        Row {
            id: id.to_owned(),
            title: id.to_owned(),
            full_title: None,
            folders: Vec::new(),
            badges: Vec::new(),
            attachments: Vec::new(),
            children: Vec::new(),
            changed_at: None,
            state: None,
            answered: 0,
            last_verdict: None,
            adoption: None,
            can_join: Vec::new(),
        }
    }

    fn data_of(live: &Live) -> PickerData {
        live.data(&[]).expect("something to list")
    }

    /// A daemon that said everything but what it knows of pull requests.
    fn live(tree: Tree, list: SessionList) -> Live {
        let mut live = Live::default();
        live.refused(Followed::Fleet, "not served".to_owned());
        live.tree(snapshot(tree));
        live.sessions(snapshot(list));
        live
    }

    #[test]
    fn nothing_is_listed_until_the_sessions_and_the_worktrees_are_there() {
        let mut live = Live::default();
        live.tree(snapshot(outside(&["/git/gmq/main"])));
        live.sessions(snapshot(SessionList::default()));
        assert!(live.data(&[]).is_none());

        live.refused(Followed::Fleet, "not served".to_owned());

        assert_eq!(data_of(&live).worktrees.len(), 1);
        assert_eq!(live.trouble(), Some("not served"));
        assert_eq!(live.no_daemon(), None);
    }

    #[test]
    fn what_was_listed_stays_when_the_daemon_goes_and_says_that_it_may_be_old() {
        let mut live = live(outside(&["/git/gmq/main"]), SessionList::default());

        for what in [Followed::Fleet, Followed::Tree, Followed::Sessions] {
            live.refused(what, "no daemon".to_owned());
        }

        assert_eq!(data_of(&live).worktrees.len(), 1);
        assert_eq!(live.no_daemon(), None);
        assert_eq!(live.trouble(), Some("no daemon"));
    }

    #[test]
    fn without_a_project_the_worktrees_are_listed_under_their_configured_project() {
        let live = live(
            outside(&["/git/gmq/main", "/git/gmq/login"]),
            SessionList {
                sessions: vec![session_at("/git/gmq/login")],
                terminals: Vec::new(),
            },
        );

        let data = data_of(&live);
        let rows = Rows::build(
            &data.sessions,
            &data.worktrees,
            &data.projects,
            &[],
            &[],
            0,
            &Here::default(),
        );

        let titles: Vec<&str> = rows.groups.iter().map(|it| it.label.as_str()).collect();
        assert_eq!(titles, ["gmq"]);
        assert!(matches!(
            rows.rows[..],
            [
                ListRow::Group(_),
                ListRow::Session { session: 0, .. },
                ListRow::Worktree { .. }
            ]
        ));
        assert_eq!(data.projects[0].aliases, ["g"]);
        assert!(data.sessions[0].live);
    }

    #[test]
    fn a_project_lists_its_folders_too_and_knows_which_worktrees_are_adopted() {
        let mut contents = Contents::default();
        let discovered = |path: &str| Discovered {
            worktree: worktree(path),
            proposed: None,
        };
        contents.discovered.push(discovered("/git/kp/main"));
        let mut below = Contents::default();
        below.discovered.push(discovered("/git/kp/0.19/main"));
        contents.folders.push(komrade_workspaces_api::Folder {
            name: "0.19".parse().unwrap(),
            contents: below,
        });
        let tree = Tree {
            projects: vec![ProjectTree {
                name: "kp".parse().unwrap(),
                status: ProjectStatus::Ready,
                contents,
            }],
            ..Tree::default()
        };
        let live = live(tree, SessionList::default());

        let paths: Vec<PathBuf> = data_of(&live)
            .worktrees
            .into_iter()
            .map(|it| it.path)
            .collect();

        assert_eq!(
            paths,
            [Path::new("/git/kp/main"), Path::new("/git/kp/0.19/main")]
        );
        let measured: Vec<Option<String>> = live
            .to_measure()
            .into_iter()
            .map(|of| of.project.map(|name| name.to_string()))
            .collect();
        assert_eq!(measured, [Some("kp".to_owned()), None]);
    }

    #[test]
    fn the_shell_of_a_worktree_is_its_row_and_what_i_started_next_to_it_is_listed() {
        let mine = |name| terminal(name, "/git/gmq/login", StartedBy::NotKnown);
        let is_its_shell = |terminal| Terminal {
            is_shell: true,
            ..terminal
        };
        let shell = is_its_shell(terminal("gmq/login", "/git/gmq/login", StartedBy::Komrade));
        let listed = |terminals: Vec<Terminal>| {
            let list = SessionList {
                sessions: Vec::new(),
                terminals,
            };
            let data = data_of(&live(outside(&["/git/gmq/login"]), list));
            assert!(data.worktrees[0].live);
            let names = data.tmux_sessions.into_iter().map(|it| it.name);
            names.collect::<Vec<_>>()
        };

        assert!(listed(vec![is_its_shell(mine("notes"))]).is_empty());
        assert_eq!(listed(vec![shell, mine("notes")]), ["notes"]);
        assert_eq!(
            listed(vec![mine("notes"), is_its_shell(mine("more"))]),
            ["notes"],
            "the row is the one that it opens"
        );
    }

    #[test]
    fn what_runs_on_in_a_directory_that_is_gone_is_named_but_for_the_shell_of_komrade() {
        let list = SessionList {
            sessions: Vec::new(),
            terminals: vec![
                terminal("gmq/login", "/git/gmq/login", StartedBy::Komrade),
                terminal("notes", "/git/gmq/login/docs", StartedBy::NotKnown),
                terminal("other", "/git/gmq/login-2", StartedBy::NotKnown),
            ],
        };

        let live = live(Tree::default(), list);

        assert_eq!(live.left_running_in(Path::new("/git/gmq/login")), ["notes"]);
    }

    #[test]
    fn a_worktree_has_the_pull_request_of_its_row_and_its_build_directories() {
        let mut live = live(
            outside(&["/git/gmq/login", "/git/gmq/main"]),
            SessionList::default(),
        );
        let merged = Attachment::MergedPullRequest {
            number: 83,
            code: None,
            checkout: CheckoutAt::MergedCommit,
            details: None,
        };
        let closed = Attachment::UnmergedPullRequest {
            number: 12,
            code: None,
            state: UnmergedState::Closed,
            title: "Log in".to_owned(),
            base: "main".to_owned(),
            url: "https://github.com/acme/gmq/pull/12".to_owned(),
        };
        let mut parent = row("/git/gmq/login", vec![merged]);
        parent.children.push(row("/git/gmq/main", vec![closed]));
        live.inbox(snapshot(Inbox {
            sources: Vec::new(),
            groups: vec![Group {
                id: "gmq".to_owned(),
                title: None,
                rows: vec![parent],
            }],
        }));
        live.sizes(
            BuildDirectoriesIn { project: None },
            snapshot(BuildSizes {
                worktrees: vec![BuildSize {
                    path: "/git/gmq/login".into(),
                    bytes: 7,
                    directories: vec![BuildDirectory {
                        path: "/git/gmq/login/target".into(),
                        bytes: 7,
                    }],
                }],
            }),
        );

        let worktrees = data_of(&live).worktrees;

        let states: Vec<_> = worktrees
            .iter()
            .filter_map(|it| it.pull_request.as_ref())
            .map(|it| (it.number, it.state, it.base.as_deref()))
            .collect();
        assert_eq!(
            states,
            [
                (83, PickerPullRequestState::Merged, None),
                (12, PickerPullRequestState::Closed, Some("main")),
            ]
        );
        let change = worktrees[0].change.as_ref().unwrap();
        assert_eq!(change.branch, "login");
        assert_eq!(worktrees[0].build_size(), Some(7));
        assert_eq!(worktrees[1].build_size(), None);
    }
}
