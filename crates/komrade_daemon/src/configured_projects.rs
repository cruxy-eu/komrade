//! The worktrees of this machine that are in no project: those of the projects configured in `[projects]`, and those of
//! the repositories that sessions live in. How they are found, and their rows in the inbox.
//!
//! It leaves with `[projects]`, once every worktree is in a project.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_git::{GitBackend, GitoxideBackend};
use komrade_kernel::{BranchName, RemoteUrl, RemoteUrlError};
use komrade_machine::config::ProjectsConfig;
use komrade_machine::workspace::{ConfiguredProjectDir, child_dirs};
use komrade_review_inbox::{GroupId, StatedGroup, StatedRow};
use komrade_workspaces::{
    FindOutsideError, FoundWorktree, InConfiguredProject, OutsideProjects, OutsideWorktree, Tree,
    WorktreeKind,
};

use crate::checkouts::row_id;
use crate::control::Mounted;
use crate::rows::Known;

/// The worktrees in the directories of `projects`, and those of the repositories that the sessions live in.
///
/// A directory of a configured project is searched one level deep, and every worktree of a repository there is found,
/// wherever it is.
pub(crate) struct InConfiguredProjectsAndSessions {
    projects: ProjectsConfig,
    mounted: Arc<Mounted>,
    refused: Arc<Mutex<Refused>>,
}

/// Why the `origin` of a clone names no repository, by its git directory.
type Refused = BTreeMap<PathBuf, RemoteUrlError>;

impl InConfiguredProjectsAndSessions {
    pub(crate) fn new(projects: ProjectsConfig, mounted: Arc<Mounted>) -> Self {
        Self {
            projects,
            mounted,
            refused: Arc::default(),
        }
    }
}

impl OutsideProjects for InConfiguredProjectsAndSessions {
    async fn find(&self) -> Result<Vec<OutsideWorktree>, FindOutsideError> {
        let failed = |reason: String| FindOutsideError { reason };
        let sessions = match self.mounted.served_sessions.get() {
            Some(sessions) => listed(|| sessions.list())
                .await
                .ok_or_else(|| failed("the sessions could not be listed".to_owned()))?
                .sessions
                .into_iter()
                .map(|session| session.directory)
                .collect(),
            None => Vec::new(),
        };
        let projects = self.projects.clone();
        let refused = Arc::clone(&self.refused);
        let found = tokio::task::spawn_blocking(move || {
            let (found, now) = find(&projects, &sessions);
            let mut refused = refused.lock().unwrap_or_else(PoisonError::into_inner);
            for (clone, error) in &now {
                if refused.get(clone) != Some(error) {
                    tracing::warn!(clone = %clone.display(), %error, "a clone counts as having no repository");
                }
            }
            *refused = now;
            found
        });
        found.await.map_err(|error| failed(error.to_string()))
    }
}

/// How the sessions are listed again when they could not be: the next search may be minutes away, and until one of these
/// did not fail nothing counts as gone.
const LIST_AGAIN: ExponentialBuilder = ExponentialBuilder::new()
    .with_min_delay(Duration::from_millis(250))
    .with_max_delay(Duration::from_secs(2))
    .with_max_times(5);

/// What `list` says, which is asked again while it says nothing.
async fn listed<T, F: Future<Output = Option<T>>>(list: impl Fn() -> F) -> Option<T> {
    let list = || {
        let said = list();
        async { said.await.ok_or(()) }
    };
    list.retry(LIST_AGAIN).await.ok()
}

/// Every worktree of `projects` and of the repositories at `sessions`, each in the deepest directory of a configured
/// project around it, and the clones whose `origin` is a mistake.
fn find(projects: &ProjectsConfig, sessions: &[PathBuf]) -> (Vec<OutsideWorktree>, Refused) {
    let mut found = BTreeMap::new();
    let mut refused = Refused::new();
    let mut directories = Vec::new();
    for directory in projects.dirs() {
        worktrees_of(&directory.path, &mut found, &mut refused);
        // A directory that is a worktree itself holds none.
        if found.contains_key(&directory.path) {
            continue;
        }
        for child in child_dirs(&directory.path) {
            worktrees_of(&child, &mut found, &mut refused);
        }
        directories.push(directory);
    }
    for session in sessions {
        if let Ok(path) = session.canonicalize() {
            worktrees_of(&path, &mut found, &mut refused);
        }
    }
    let names = projects.projects();
    let found = found.into_values().map(|worktree| {
        let directory = ConfiguredProjectDir::containing(&directories, &worktree.path);
        let configured_project = directory.map(|directory| InConfiguredProject {
            name: directory.name(),
            aliases: names
                .get(&directory.project)
                .into_iter()
                .flat_map(|project| &project.aliases)
                .map(|alias| directory.called(alias))
                .collect(),
            directory: directory.path.clone(),
        });
        OutsideWorktree {
            worktree,
            configured_project,
        }
    });
    (found.collect(), refused)
}

/// Adds every worktree of the repository at `directory` whose directory is there to `found`, unless that one is among
/// them or holds no `.git`.
fn worktrees_of(
    directory: &Path,
    found: &mut BTreeMap<PathBuf, FoundWorktree>,
    refused: &mut Refused,
) {
    if found.contains_key(directory) || !directory.join(".git").exists() {
        return;
    }
    let Ok(git) = GitoxideBackend::open(Some(&directory.to_path_buf()), HashMap::new()) else {
        return;
    };
    let (Ok(worktrees), Ok(clone)) = (git.list_worktrees(), git.common_dir()) else {
        return;
    };
    let named = git.origin_url().ok().flatten();
    let origin = match named.map(|url| url.parse::<RemoteUrl>()) {
        Some(Ok(origin)) => Some(origin),
        None | Some(Err(RemoteUrlError::Local)) => None,
        Some(Err(error)) => {
            refused.insert(clone, error);
            None
        }
    };
    for worktree in worktrees.into_iter().filter(|it| it.path.is_dir()) {
        let kind = if worktree.path.join(".git").is_dir() {
            WorktreeKind::Clone
        } else {
            WorktreeKind::Linked
        };
        let read = FoundWorktree {
            origin: origin.clone(),
            branch: worktree
                .branch
                .and_then(|branch| BranchName::new(&branch).ok()),
            kind,
            path: worktree.path.clone(),
        };
        found.insert(worktree.path, read);
    }
}

/// A row for each worktree of `tree` that is in no project and is there: those in a configured project first, by its
/// directory, and then by path.
///
/// - Its group is its configured project, and the directory it is in when it is in none.
/// - Its title is what it is called below its configured project.
/// - It is listed under the worktree of the session that started one of its sessions:
///   the registry keeps the directory a session was started in, and a session lives in that directory.
pub(crate) fn outside_rows(tree: &Tree, known: &Known<'_>) -> Vec<StatedRow> {
    let lives_in = |path: &Path| known.sessions.iter().any(|it| it.worktree == path);
    let started_by = |started_in: &Path, own: &Path| {
        let others = tree.outside.iter().map(|it| it.worktree.path.as_path());
        others
            .filter(|other| *other != own && started_in.starts_with(other) && lives_in(other))
            .max_by_key(|other| other.components().count())
            .map(row_id)
    };
    let mut outside: Vec<&OutsideWorktree> = tree.outside.iter().collect();
    outside.sort_by_key(|it| {
        let directory = it
            .configured_project
            .as_ref()
            .map(|project| &project.directory);
        (directory.is_none(), directory, &it.worktree.path)
    });
    let there = outside.into_iter().filter_map(|it| {
        let path = &it.worktree.path;
        Some((
            it.configured_project.as_ref(),
            path,
            known.checkouts.get(path)?,
        ))
    });
    there
        .map(|(project, path, checkout)| {
            let (group, title) = listed_in(project, path);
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
fn listed_in(project: Option<&InConfiguredProject>, path: &Path) -> (StatedGroup, String) {
    let Some(InConfiguredProject {
        name, directory, ..
    }) = project
    else {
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
    let group = StatedGroup {
        id: GroupId::of_configured_project(name),
        title: Some(name.clone()),
    };
    let title = match path.strip_prefix(directory) {
        Ok(below) if !below.as_os_str().is_empty() => below.display().to_string(),
        _ => name.clone(),
    };
    (group, title)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::process::Command;

    use chrono::TimeZone;
    use komrade_kernel::{Repository, SessionId};
    use komrade_machine::config::ProjectConfig;
    use komrade_review::{ChangeId, Timestamp};
    use komrade_review_inbox::{Attachment, RowId};
    use komrade_workspaces::{Checkouts, IfWorkIsLost, WorktreeToRemove};
    use komrade_workspaces_git::GitCheckouts;

    use super::*;
    use crate::checkouts::{Checkout, LivingSession};

    const CLONE: &str = "/work/widgets/.bare";
    const WIDGETS: &str = "example.com/acme/widgets";
    const SESSION: &str = "a1b2c3d4";
    const AGENT: &str = "e5f6a7b8";

    /// A worktree at `path`, with `branch` checked out, in the configured project `acme/widgets`, at `/work/widgets`,
    /// when it is below that.
    fn worktree(path: &str, branch: Option<&str>) -> OutsideWorktree {
        let directory = Path::new("/work/widgets");
        OutsideWorktree {
            worktree: FoundWorktree {
                path: path.into(),
                origin: Some(RemoteUrl::ssh(&WIDGETS.parse().unwrap())),
                branch: branch.map(|branch| branch.parse().unwrap()),
                kind: WorktreeKind::Linked,
            },
            configured_project: Path::new(path).starts_with(directory).then(|| {
                InConfiguredProject {
                    name: "acme/widgets".into(),
                    aliases: vec![],
                    directory: directory.into(),
                }
            }),
        }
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

    /// The rows of `outside`, where every worktree but the one at `gone` is there, in the clone at [`CLONE`].
    fn rows(
        outside: Vec<OutsideWorktree>,
        sessions: &[LivingSession],
        gone: Option<&str>,
    ) -> Vec<StatedRow> {
        let there = outside.iter().map(|it| &it.worktree);
        let there = there.filter(|it| gone.is_none_or(|gone| it.path != Path::new(gone)));
        let checkouts = there.map(|it| {
            let checkout = Checkout {
                path: it.path.clone(),
                branch: it.branch.as_ref().map(ToString::to_string),
                clone: Some(CLONE.into()),
            };
            (it.path.clone(), checkout)
        });
        let repositories: HashMap<PathBuf, Repository> =
            HashMap::from([(CLONE.into(), WIDGETS.parse().unwrap())]);
        let known = Known {
            checkouts: &checkouts.collect(),
            sessions,
            repositories: &repositories,
            heads: &HashMap::new(),
            alive: &crate::checkouts::AliveTerminals::new(),
        };
        let projects = Vec::new();
        outside_rows(
            &Tree {
                projects,
                outside,
                ..Tree::default()
            },
            &known,
        )
    }

    #[test]
    fn a_worktree_is_a_row_of_its_configured_project_with_its_sessions_and_its_branch_attached() {
        let rows = rows(
            vec![
                worktree("/elsewhere/widgets", Some("feature/two")),
                worktree("/work/widgets/main", Some("main")),
                worktree("/work/widgets/one", Some("feature/one")),
            ],
            &[session(SESSION, "/work/widgets/one")],
            None,
        );

        let the_project = Some(StatedGroup {
            id: GroupId::new("configured-project:acme/widgets"),
            title: Some("acme/widgets".to_owned()),
        });
        let at = |path: &str| Attachment::Worktree { path: path.into() };
        assert_eq!(
            rows,
            [
                StatedRow {
                    group: the_project.clone(),
                    attachments: vec![at("/work/widgets/main"), attached_branch("main", None)],
                    ..StatedRow::new(RowId::new("worktree:/work/widgets/main"), "main")
                },
                StatedRow {
                    group: the_project,
                    attachments: vec![
                        at("/work/widgets/one"),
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
                        at("/elsewhere/widgets"),
                        attached_branch("feature/two", None),
                    ],
                    ..StatedRow::new(RowId::new("worktree:/elsewhere/widgets"), "widgets")
                },
            ]
        );
    }

    #[test]
    fn a_worktree_is_listed_under_the_one_of_the_session_that_started_its_session() {
        let started_in_a_session = LivingSession {
            branch: "feature/two".to_owned(),
            started_from: Some("feature/one".to_owned()),
            started_in: Some(PathBuf::from("/work/widgets/one/src")),
            ..session(AGENT, "/work/widgets/agent")
        };

        let rows = rows(
            vec![
                worktree("/work/widgets/agent", Some("feature/two")),
                worktree("/work/widgets/gone", Some("feature/three")),
                worktree("/work/widgets/main", Some("main")),
                worktree("/work/widgets/one", Some("feature/one")),
            ],
            &[session(SESSION, "/work/widgets/one"), started_in_a_session],
            Some("/work/widgets/gone"),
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

    fn git(directory: &Path, args: &[&str]) {
        let ran = Command::new("git")
            .args(args)
            .current_dir(directory)
            .output();
        let ran = ran.expect("git runs");
        assert!(ran.status.success(), "{ran:?}");
    }

    /// A repository with one commit on `main`, at `path`. It says who I am itself.
    fn repository(path: &Path) {
        std::fs::create_dir_all(path).unwrap();
        git(path, &["init", "--quiet", "--initial-branch", "main"]);
        git(path, &["config", "user.name", "Me"]);
        git(path, &["config", "user.email", "me@example.com"]);
        git(path, &["commit", "--quiet", "--allow-empty", "-m", "one"]);
    }

    #[test]
    fn a_configured_project_is_searched_one_level_deep_with_every_worktree_of_its_repositories_and_of_sessions()
     {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let main = root.join("cruxy/hq/main");
        repository(&main);
        repository(&root.join("cruxy/hq/deep/down"));
        repository(&root.join("notes"));
        repository(&root.join("nobody/knows"));
        let origin = ["config", "remote.origin.url"];
        git(
            &main,
            &[&origin[..], &["https://example.com/acme/widgets"]].concat(),
        );
        git(
            &root.join("notes"),
            &[&origin[..], &["https://example.com/acme/no@tes"]].concat(),
        );
        let elsewhere = root.join("elsewhere/login");
        let made = ["worktree", "add", "--quiet", "-b", "login"];
        git(&main, &[&made[..], &[elsewhere.to_str().unwrap()]].concat());
        let projects = ProjectsConfig(BTreeMap::from([(
            "cruxy".to_owned(),
            ProjectConfig {
                paths: vec![format!("{}/cruxy/*", root.display())],
                aliases: vec!["cx".to_owned()],
                ..ProjectConfig::default()
            },
        )]));

        let (found, refused) = find(&projects, &[root.join("notes"), root.join("gone")]);

        let outline: Vec<_> = found
            .iter()
            .map(|it| {
                let below = it.worktree.path.strip_prefix(&root).unwrap();
                let project = it.configured_project.as_ref().map(|it| it.name.as_str());
                (below.to_str().unwrap(), it.worktree.kind, project)
            })
            .collect();
        assert_eq!(
            outline,
            [
                ("cruxy/hq/main", WorktreeKind::Clone, Some("cruxy/hq")),
                ("elsewhere/login", WorktreeKind::Linked, None),
                ("notes", WorktreeKind::Clone, None),
            ]
        );
        let project = found[0].configured_project.as_ref().unwrap();
        assert_eq!(project.aliases, ["cx/hq"]);
        assert_eq!(project.directory, root.join("cruxy/hq"));
        let named = |at: usize| found[at].worktree.repository().map(ToString::to_string);
        assert_eq!(named(1).as_deref(), Some(WIDGETS));
        assert_eq!(named(2), None);
        let clones: Vec<_> = refused.into_keys().collect();
        assert_eq!(clones, [root.join("notes/.git")]);
    }
    #[tokio::test]
    async fn a_worktree_next_to_a_bare_clone_goes_and_one_without_its_git_link_is_listed_and_stays()
    {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        repository(&root.join("origin"));
        let hq = root.join("cruxy/hq");
        std::fs::create_dir_all(&hq).unwrap();
        git(
            &hq,
            &["clone", "--quiet", "--bare", "../../origin", ".bare"],
        );
        std::fs::write(hq.join(".git"), "gitdir: ./.bare\n").unwrap();
        let all = "+refs/heads/*:refs/remotes/origin/*";
        git(&hq, &["config", "remote.origin.fetch", all]);
        git(&hq, &["fetch", "--quiet"]);
        for name in ["login", "left"] {
            git(&hq, &["worktree", "add", "--quiet", "-b", name, name]);
        }
        std::fs::remove_file(hq.join("left/.git")).unwrap();
        std::fs::write(hq.join("left/mine"), "text").unwrap();
        let projects = ProjectsConfig(BTreeMap::from([(
            "hq".to_owned(),
            ProjectConfig {
                paths: vec![hq.display().to_string()],
                ..ProjectConfig::default()
            },
        )]));
        let listed = || {
            let (found, _) = find(&projects, &[]);
            let paths = found.into_iter().map(|it| it.worktree.path);
            let is_made = |path: &PathBuf| path.parent() == Some(&hq) && !path.ends_with(".bare");
            paths.filter(is_made).collect()
        };
        let before: Vec<PathBuf> = listed();

        let mut removed = Vec::new();
        for path in &before {
            let worktree = WorktreeToRemove {
                path: path.clone(),
                if_work_is_lost: IfWorkIsLost::Refuse,
                named: BTreeSet::new(),
                merged_at: None,
            };
            removed.push(GitCheckouts.remove(&worktree, &hq).await.is_ok());
        }

        assert_eq!(before, [hq.join("left"), hq.join("login")]);
        assert_eq!(removed, [false, true]);
        assert_eq!(listed(), [hq.join("left")]);
        assert!(hq.join("left/mine").exists());
    }

    #[tokio::test(start_paused = true)]
    async fn sessions_that_cannot_be_listed_for_a_moment_are_listed_again() {
        let asked = std::cell::Cell::new(0);
        let after = |failures| {
            asked.set(0);
            let asked = &asked;
            listed(move || {
                asked.set(asked.get() + 1);
                let said = (asked.get() > failures).then_some("the sessions");
                async move { said }
            })
        };

        let soon = after(2).await;
        let never = after(usize::MAX).await;

        assert_eq!(soon, Some("the sessions"));
        assert_eq!(never, None);
        assert_eq!(asked.get(), 6, "it gives up");
    }
}
