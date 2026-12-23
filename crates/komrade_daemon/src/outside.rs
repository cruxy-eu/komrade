//! The rows of the checkouts that only the overview knows, as the session picker lists them: under their project of
//! `[projects]`, or under their directory.
//!
//! It is the one part of the rows that reads the cache of the overview and hears its events. It leaves with
//! `[projects]` and the overview, in step A6 of the plan: with it go this file, and `outside` in
//! [`CheckoutReporter`](crate::CheckoutReporter).

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_api_spec::Event;
use komrade_kernel::{RemoteUrlError, Repository};
use komrade_machine::workspace::{ProjectDir, Workspace, WorkspaceCache, WorkspaceWorktree};
use komrade_review_inbox::{GroupId, StatedGroup, StatedRow};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::checkouts::{Checkout, origin_of, row_id};
use crate::events::EventBus;
use crate::rows::Known;

/// What the overview says without being asked.
pub(crate) struct OutsideNews(broadcast::Receiver<Event>);

impl OutsideNews {
    /// Hears every change of the overview that `events` carries from now on.
    pub(crate) fn of(events: &EventBus) -> Self {
        Self(events.subscribe())
    }

    /// Waits until the overview says something that a row is made of.
    pub(crate) async fn changed(&mut self) {
        loop {
            match self.0.recv().await {
                Ok(event) if may_change_rows(&event) => return,
                Ok(_) => {}
                // What was missed may have been a change, and stating the same set again changes nothing.
                Err(RecvError::Lagged(_)) => return,
                // The daemon ends, and nothing more is said.
                Err(RecvError::Closed) => std::future::pending().await,
            }
        }
    }
}

/// What the overview knew of its checkouts when it was last [looked at](Self::look).
#[derive(Clone)]
pub(crate) struct Outside {
    cache: Arc<WorkspaceCache>,
    workspace: Workspace,
    origins: Origins,
}

impl Outside {
    pub(crate) fn new(cache: Arc<WorkspaceCache>) -> Self {
        Self {
            cache,
            workspace: Workspace::default(),
            origins: Origins::default(),
        }
    }

    /// Takes what the overview knows now. It searches nothing.
    pub(crate) fn look(&mut self) {
        self.workspace = self.cache.workspace(Vec::new());
        let origins = origins(&self.workspace, &self.origins);
        for (clone, error) in origins.refused_since(&self.origins) {
            tracing::warn!(clone = %clone.display(), %error, "a clone counts as having no repository");
        }
        self.origins = origins;
    }

    /// The checkouts whose directory is there. The overview reads them again only while someone reads it, so it may
    /// know one that is gone.
    pub(crate) fn checkouts(&self) -> Vec<Checkout> {
        still_there(&self.workspace)
    }

    /// The repository that each clone is of, by its git directory.
    pub(crate) fn repositories(&self) -> &HashMap<PathBuf, Repository> {
        &self.origins.repositories
    }

    /// The row of each checkout that the overview knows, in its order.
    pub(crate) fn rows(&self, known: &Known<'_>) -> Vec<StatedRow> {
        rows(&self.workspace, known)
    }
}

/// What the `origin` of each clone says, by the clone's git directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Origins {
    /// The repository that it names.
    /// It is read once: the overview knows a clone by its directory, and not what it is a clone of.
    repositories: HashMap<PathBuf, Repository>,
    /// Why it names none. It is read each time, since the user may set another.
    refused: HashMap<PathBuf, RemoteUrlError>,
}

impl Origins {
    /// The clones that are refused, and were not for the same reason `before`.
    fn refused_since(&self, before: &Self) -> Vec<(&PathBuf, &RemoteUrlError)> {
        self.refused
            .iter()
            .filter(|(clone, error)| before.refused.get(*clone) != Some(*error))
            .collect()
    }
}

/// Whether `event` tells of something that a row is made of.
///
/// It names every event: a new one does not compile until it is said here whether it counts.
fn may_change_rows(event: &Event) -> bool {
    match event {
        Event::OverviewChanged | Event::SessionRemoved { .. } => true,
        Event::IssueCreated { .. }
        | Event::IssueMoved { .. }
        | Event::IssueEnabledChanged { .. }
        | Event::IssueDeleted { .. } => false,
    }
}

/// What the `origin` of each clone of `workspace` says: the repositories in `known`, and for any other clone what is
/// read now. A clone that is gone is forgotten, and one with no `origin`, or with a path as its `origin`, is left out.
fn origins(workspace: &Workspace, known: &Origins) -> Origins {
    let clones: BTreeSet<&PathBuf> = worktrees(workspace)
        .filter_map(|(_, worktree)| worktree.repository.as_ref())
        .collect();
    let mut origins = Origins::default();
    for clone in clones {
        let named = match known.repositories.get(clone) {
            Some(repository) => Some(Ok(repository.clone())),
            None => origin_of(clone),
        };
        match named {
            Some(Ok(repository)) => {
                origins.repositories.insert(clone.clone(), repository);
            }
            None | Some(Err(RemoteUrlError::Local)) => {}
            Some(Err(error)) => {
                origins.refused.insert(clone.clone(), error);
            }
        }
    }
    origins
}

/// Every worktree of `workspace`, with the project it is in, when it is in one.
fn worktrees(
    workspace: &Workspace,
) -> impl Iterator<Item = (Option<&ProjectDir>, &WorkspaceWorktree)> {
    let in_projects = workspace.groups.iter().flat_map(|group| {
        group
            .worktrees
            .iter()
            .map(|worktree| (Some(&group.dir), worktree))
    });
    let ungrouped = workspace.ungrouped.iter().map(|worktree| (None, worktree));
    in_projects.chain(ungrouped)
}

/// The checkouts that `workspace` knows and whose directory is there, each on the branch that git says it has now.
fn still_there(workspace: &Workspace) -> Vec<Checkout> {
    worktrees(workspace)
        .filter(|(_, worktree)| worktree.path.exists())
        .map(|(_, worktree)| Checkout {
            clone: worktree.repository.clone(),
            ..Checkout::at(&worktree.path, worktree.branch.clone())
        })
        .collect()
}

/// A row for every worktree of `workspace`, in the overview's order.
///
/// - Its group is its project, and the directory it is in when it is in no project.
/// - Its title is what it is called below its project.
/// - It is listed under the worktree of the session that started one of its sessions:
///   the registry keeps the directory a session was started in, and a session lives in that directory.
///
/// One that `known` has not, because its directory is gone, is as the overview knew it.
fn rows(workspace: &Workspace, known: &Known<'_>) -> Vec<StatedRow> {
    let lives_in = |path: &Path| known.sessions.iter().any(|it| it.worktree == path);
    let started_by = |started_in: &Path, own: &Path| {
        worktrees(workspace)
            .map(|(_, other)| other.path.as_path())
            .filter(|other| *other != own && started_in.starts_with(other) && lives_in(other))
            .max_by_key(|other| other.components().count())
            .map(row_id)
    };
    worktrees(workspace)
        .map(|(project, worktree)| {
            let path = &worktree.path;
            let (group, title) = listed_in(project, path);
            let as_it_was;
            let checkout = match known.checkouts.get(path) {
                Some(checkout) => checkout,
                None => {
                    as_it_was = Checkout {
                        path: path.clone(),
                        branch: worktree.branch.clone(),
                        clone: worktree.repository.clone(),
                    };
                    &as_it_was
                }
            };
            StatedRow {
                group: Some(group),
                parent: known
                    .living_at(path)
                    .filter_map(|session| session.started_in.as_deref())
                    .find_map(|started_in| started_by(started_in, path)),
                ..known.row_of(checkout, &title)
            }
        })
        .collect()
}

/// The group of the worktree at `path`, which is in `project` when it is in one, and what it is called there.
fn listed_in(project: Option<&ProjectDir>, path: &Path) -> (StatedGroup, String) {
    let Some(dir) = project else {
        let directory = path.parent().unwrap_or(path).display().to_string();
        let title = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let group = StatedGroup {
            id: GroupId::new(&format!("directory:{directory}")),
            title: Some(directory),
        };
        return (group, title);
    };
    let name = dir.name();
    let group = StatedGroup {
        id: GroupId::new(&format!("project:{name}")),
        title: Some(name.clone()),
    };
    let title = match path.strip_prefix(&dir.path) {
        Ok(below) if !below.as_os_str().is_empty() => below.display().to_string(),
        _ => name,
    };
    (group, title)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_kernel::SessionId;
    use komrade_machine::workspace::{Project, ProjectName, WorktreeGroup};
    use komrade_review::{BranchName, ChangeId, CommitId, FetchSource, LocalHead, Timestamp};
    use komrade_review_inbox::{Attachment, RowId};
    use komrade_tmux::TmuxSession;

    use super::*;
    use crate::checkouts::{BranchHead, LivingSession};

    const CLONE: &str = "/work/widgets/.bare";
    const WIDGETS: &str = "example.com/acme/widgets";
    const SESSION: &str = "a1b2c3d4";
    const AGENT: &str = "e5f6a7b8";

    /// A worktree of the clone at [`CLONE`], at `path`, with `branch` checked out.
    fn worktree(path: &str, branch: Option<&str>) -> WorkspaceWorktree {
        WorkspaceWorktree {
            path: PathBuf::from(path),
            branch: branch.map(str::to_owned),
            shell_live: false,
            build_dirs: None,
            repository: Some(PathBuf::from(CLONE)),
        }
    }

    /// A workspace whose project `acme` holds `worktrees` in its directory `acme/widgets`, at `/work/widgets`.
    fn in_widgets(worktrees: Vec<WorkspaceWorktree>) -> Workspace {
        Workspace {
            projects: Project::by_name([Project {
                name: ProjectName::new("acme"),
                aliases: Vec::new(),
            }]),
            groups: vec![WorktreeGroup {
                dir: ProjectDir {
                    project: ProjectName::new("acme"),
                    path: PathBuf::from("/work/widgets"),
                    below: PathBuf::from("widgets"),
                },
                worktrees,
            }],
            ungrouped: Vec::new(),
        }
    }

    /// What the remote of the clone at [`CLONE`] names.
    fn known() -> HashMap<PathBuf, Repository> {
        HashMap::from([(PathBuf::from(CLONE), WIDGETS.parse().unwrap())])
    }

    /// The session `id`, which lives in the worktree at `worktree`,
    /// and was started on `feature/one`, from `main`, in `/work/widgets/main`.
    fn session(id: &str, worktree: &str) -> LivingSession {
        LivingSession {
            id: SessionId::from(id),
            name: format!("widgets/{id}"),
            workspace: None,
            worktree: PathBuf::from(worktree),
            branch: "feature/one".to_owned(),
            started_from: Some("main".to_owned()),
            started_in: Some(PathBuf::from("/work/widgets/main")),
            started_at: started(),
        }
    }

    /// When the sessions of these tests were started.
    fn started() -> Timestamp {
        chrono::Utc.with_ymd_and_hms(2026, 11, 30, 8, 0, 0).unwrap()
    }

    /// The group of the project `acme/widgets`.
    fn the_project() -> Option<StatedGroup> {
        Some(StatedGroup {
            id: GroupId::new("project:acme/widgets"),
            title: Some("acme/widgets".to_owned()),
        })
    }

    /// The branch `name` of `widgets`, as something attached, with `base`.
    fn attached_branch(name: &str, base: Option<&str>) -> Attachment {
        Attachment::Branch {
            change: ChangeId {
                repository: WIDGETS.parse().unwrap(),
                branch: BranchName::new(name).unwrap(),
            },
            base: base.map(|base| BranchName::new(base).unwrap()),
        }
    }

    /// The commit that `feature/one` of the clone at [`CLONE`] is at.
    const COMMIT: &str = "1111111111111111111111111111111111111111";

    /// The rows of `workspace`, whose checkouts are as the overview knew them.
    fn rows(
        workspace: &Workspace,
        sessions: &[LivingSession],
        repositories: &HashMap<PathBuf, Repository>,
        heads: &HashMap<PathBuf, HashMap<String, BranchHead>>,
        tmux: &[TmuxSession],
    ) -> Vec<StatedRow> {
        let known = Known {
            checkouts: &HashMap::new(),
            sessions,
            repositories,
            heads,
            tmux,
        };
        super::rows(workspace, &known)
    }

    #[test]
    fn a_worktree_is_a_row_of_its_project_with_its_sessions_and_its_branch_attached() {
        let workspace = Workspace {
            ungrouped: vec![worktree("/elsewhere/widgets", Some("feature/two"))],
            ..in_widgets(vec![
                worktree("/work/widgets/main", Some("main")),
                worktree("/work/widgets/one", Some("feature/one")),
            ])
        };

        let rows = rows(
            &workspace,
            &[session(SESSION, "/work/widgets/one")],
            &known(),
            &HashMap::new(),
            &[],
        );

        assert_eq!(
            rows,
            [
                StatedRow {
                    group: the_project(),
                    attachments: vec![
                        Attachment::Worktree {
                            path: PathBuf::from("/work/widgets/main"),
                        },
                        attached_branch("main", None),
                    ],
                    ..StatedRow::new(RowId::new("worktree:/work/widgets/main"), "main")
                },
                StatedRow {
                    group: the_project(),
                    attachments: vec![
                        Attachment::Worktree {
                            path: PathBuf::from("/work/widgets/one"),
                        },
                        Attachment::Session {
                            id: SessionId::from(SESSION),
                            name: format!("widgets/{SESSION}"),
                        },
                        attached_branch("feature/one", Some("main")),
                    ],
                    started_at: Some(started()),
                    ..StatedRow::new(RowId::new("worktree:/work/widgets/one"), "one")
                },
                StatedRow {
                    group: Some(StatedGroup {
                        id: GroupId::new("directory:/elsewhere"),
                        title: Some("/elsewhere".to_owned()),
                    }),
                    attachments: vec![
                        Attachment::Worktree {
                            path: PathBuf::from("/elsewhere/widgets"),
                        },
                        attached_branch("feature/two", None),
                    ],
                    ..StatedRow::new(RowId::new("worktree:/elsewhere/widgets"), "widgets")
                },
            ]
        );
    }

    #[test]
    fn a_worktree_states_the_commit_its_branch_is_at_with_where_git_finds_it() {
        let workspace = in_widgets(vec![
            worktree("/work/widgets/one", Some("feature/one")),
            worktree("/work/widgets/main", Some("main")),
        ]);
        let at = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 2, 0).unwrap();
        let commit = CommitId::new(COMMIT).unwrap();
        let heads = HashMap::from([(
            PathBuf::from(CLONE),
            HashMap::from([(
                "feature/one".to_owned(),
                BranchHead {
                    commit: commit.clone(),
                    at,
                },
            )]),
        )]);

        let rows = rows(&workspace, &[], &known(), &heads, &[]);

        let stated: Vec<Option<&LocalHead>> = rows.iter().map(|row| row.head.as_ref()).collect();
        assert_eq!(
            stated,
            [
                Some(&LocalHead {
                    commit,
                    at,
                    source: FetchSource {
                        address: CLONE.to_owned(),
                        head_ref: "refs/heads/feature/one".to_owned(),
                    },
                }),
                None,
            ],
            "a branch that git did not list has no head"
        );
    }

    #[test]
    fn a_worktree_states_when_something_last_happened_in_its_tmux_session() {
        let workspace = in_widgets(vec![
            worktree("/work/widgets/one", Some("feature/one")),
            worktree("/work/widgets/main", Some("main")),
        ]);
        let active = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 2, 0).unwrap();
        let tmux = [TmuxSession {
            name: "one".to_owned(),
            path: PathBuf::from("/work/widgets/one"),
            belongs_to: Some(PathBuf::from("/work/widgets/one")),
            activity: u64::try_from(active.timestamp()).unwrap(),
            ..TmuxSession::default()
        }];

        let rows = rows(&workspace, &[], &known(), &HashMap::new(), &tmux);

        let activity: Vec<Option<Timestamp>> = rows.iter().map(|row| row.active_at).collect();
        assert_eq!(activity, [Some(active), None]);
    }

    #[test]
    fn a_tmux_session_that_i_started_somewhere_else_has_no_row() {
        let workspace = in_widgets(vec![worktree("/work/widgets/one", Some("feature/one"))]);
        let notes = TmuxSession {
            name: "notes".to_owned(),
            path: PathBuf::from("/home/me/notes"),
            ..TmuxSession::default()
        };
        let rows_with =
            |tmux: &[TmuxSession]| rows(&workspace, &[], &known(), &HashMap::new(), tmux);

        assert_eq!(rows_with(&[notes]), rows_with(&[]));
    }

    #[test]
    fn a_worktree_without_a_branch_or_of_a_clone_that_names_no_repository_is_a_row_with_no_branch()
    {
        let of_another_clone = WorkspaceWorktree {
            repository: Some(PathBuf::from("/work/local/.git")),
            ..worktree("/work/local", Some("main"))
        };
        let workspace = Workspace {
            ungrouped: vec![worktree("/work/detached", None), of_another_clone],
            ..Workspace::default()
        };

        let rows = rows(&workspace, &[], &known(), &HashMap::new(), &[]);

        let attached: Vec<&[Attachment]> =
            rows.iter().map(|row| row.attachments.as_slice()).collect();
        assert_eq!(
            attached,
            [
                [Attachment::Worktree {
                    path: PathBuf::from("/work/detached"),
                }],
                [Attachment::Worktree {
                    path: PathBuf::from("/work/local"),
                }],
            ]
        );
    }

    #[test]
    fn a_worktree_is_listed_under_the_one_of_the_session_that_started_its_session() {
        let workspace = in_widgets(vec![
            worktree("/work/widgets/agent", Some("feature/two")),
            worktree("/work/widgets/main", Some("main")),
            worktree("/work/widgets/one", Some("feature/one")),
        ]);
        let started_in_a_session = LivingSession {
            branch: "feature/two".to_owned(),
            started_from: Some("feature/one".to_owned()),
            started_in: Some(PathBuf::from("/work/widgets/one/src")),
            ..session(AGENT, "/work/widgets/agent")
        };

        let rows = rows(
            &workspace,
            &[session(SESSION, "/work/widgets/one"), started_in_a_session],
            &known(),
            &HashMap::new(),
            &[],
        );

        let parents: Vec<(&str, Option<&str>)> = rows
            .iter()
            .map(|row| (row.title.as_str(), row.parent.as_ref().map(RowId::as_str)))
            .collect();
        assert_eq!(
            parents,
            [
                ("agent", Some("worktree:/work/widgets/one")),
                ("main", None),
                ("one", None),
            ],
            "nobody lives in the worktree of `main`, so what was started there is under nothing"
        );
    }

    #[test]
    fn a_session_says_where_a_branch_started_only_while_its_worktree_is_on_its_branch() {
        let workspace = Workspace {
            ungrouped: vec![worktree("/work/widgets/one", Some("feature/other"))],
            ..Workspace::default()
        };

        let rows = rows(
            &workspace,
            &[session(SESSION, "/work/widgets/one")],
            &known(),
            &HashMap::new(),
            &[],
        );

        assert_eq!(
            rows[0].attachments,
            [
                Attachment::Worktree {
                    path: PathBuf::from("/work/widgets/one"),
                },
                Attachment::Session {
                    id: SessionId::from(SESSION),
                    name: format!("widgets/{SESSION}"),
                },
                attached_branch("feature/other", None),
            ]
        );
    }

    #[test]
    fn a_clone_that_is_known_keeps_its_repository_and_one_that_is_gone_is_forgotten() {
        let workspace = in_widgets(vec![
            worktree("/work/widgets/main", Some("main")),
            worktree("/work/widgets/one", Some("feature/one")),
        ]);
        let mut with_one_that_is_gone = known();
        with_one_that_is_gone.insert(
            PathBuf::from("/work/gadgets/.git"),
            "example.com/acme/gadgets".parse().unwrap(),
        );
        let before = Origins {
            repositories: with_one_that_is_gone,
            refused: HashMap::new(),
        };

        let after = origins(&workspace, &before);

        assert_eq!(after.repositories, known());
        assert_eq!(after.refused, HashMap::new());
    }

    #[test]
    fn a_checkout_whose_directory_is_gone_is_not_there() {
        let here = tempfile::tempdir().unwrap();
        let path = here.path().to_str().unwrap();
        let gone = here.path().join("gone");
        let workspace = in_widgets(vec![
            worktree(path, Some("main")),
            worktree(gone.to_str().unwrap(), Some("feature/one")),
        ]);

        let there: Vec<PathBuf> = still_there(&workspace)
            .into_iter()
            .map(|it| it.path)
            .collect();

        assert_eq!(there, [here.path()]);
    }

    #[test]
    fn an_origin_that_is_refused_is_news_once_and_is_read_again() {
        let clone = tempfile::tempdir().unwrap();
        let git =
            |args: &[&str]| komrade_git::command::run_git_at(clone.path(), args).expect("git runs");
        let workspace = in_widgets(vec![WorkspaceWorktree {
            repository: Some(clone.path().to_owned()),
            ..worktree("/work/widgets/main", Some("main"))
        }]);
        git(&["init", "--quiet"]);

        git(&["config", "remote.origin.url", "/srv/git/widgets"]);
        let a_path = origins(&workspace, &Origins::default());
        git(&[
            "config",
            "remote.origin.url",
            "https://example.com/acme/wid@gets",
        ]);
        let refused = origins(&workspace, &a_path);
        let again = origins(&workspace, &refused);
        git(&[
            "config",
            "remote.origin.url",
            "https://example.com/acme/widgets",
        ]);
        let named = origins(&workspace, &again);

        assert_eq!(a_path, Origins::default(), "a path is no mistake");
        assert_eq!(refused.repositories, HashMap::new());
        assert_eq!(refused.refused_since(&a_path).len(), 1);
        assert_eq!(again.refused_since(&refused), []);
        assert_eq!(
            named,
            Origins {
                repositories: HashMap::from([(clone.path().to_owned(), WIDGETS.parse().unwrap())]),
                refused: HashMap::new(),
            }
        );
    }

    #[test]
    fn the_overview_and_a_removed_session_may_change_rows_and_an_issue_does_not() {
        assert!(may_change_rows(&Event::OverviewChanged));
        assert!(may_change_rows(&Event::SessionRemoved {
            id: SessionId::from(SESSION)
        }));
        assert!(!may_change_rows(&Event::IssueEnabledChanged {
            number: komrade_api_spec::IssueNumber::new(1),
            enabled: true,
        }));
    }
}
