//! The workspaces of each project, in the table `workspaces`: one row for each address that was ever used.

use chrono::{DateTime, Utc};
use komrade_kernel::{ProjectName, WorkspaceAddress};
use komrade_workspaces::{
    ForgottenClone, KeptWorkspaces, UnreadableWorkspace, Workspace, WorkspaceStore,
    WorkspaceStoreError,
};
use turso::transaction::TransactionBehavior;
use turso::{Connection, Row};

use crate::connection::SharedDatabase;
use crate::kept_workspace;

/// [`WorkspaceStore`] in the database of the archive: one row for each workspace.
///
/// A save replaces its row whole, in one statement. A removed workspace leaves its row with no document, so its
/// address is never handed out again. One that was only forgotten leaves its clone too, in a table of its own.
/// How its panes are laid out goes in the same transaction, however it goes.
/// A row that this build cannot read stays as it is, and is said by its address with why: the others are not held up,
/// and its name is not free again. Removing it empties it as any other.
/// One whose address is none is left out and logged, because no workspace could have that name.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteWorkspaceStore {
    database: SharedDatabase,
}

impl SqliteWorkspaceStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(reason: impl ToString) -> WorkspaceStoreError {
    WorkspaceStoreError {
        reason: reason.to_string(),
    }
}

impl WorkspaceStore for SqliteWorkspaceStore {
    async fn load(&self, project: &ProjectName) -> Result<KeptWorkspaces, WorkspaceStoreError> {
        let project = project.clone();
        let done = self.database.read(async move |connection| {
            let mut rows = connection
                .query(
                    "SELECT address, root FROM workspaces WHERE project = ?1 ORDER BY address",
                    [project.to_string()],
                )
                .await
                .map_err(failed)?;
            let mut kept = KeptWorkspaces::default();
            while let Some(row) = rows.next().await.map_err(failed)? {
                let address = text(&row, 0).and_then(|text| {
                    let text = text.ok_or_else(|| "a workspace has no address".to_owned())?;
                    kept_workspace::address(&text).map_err(|error| error.to_string())
                });
                let address = match address {
                    Ok(address) => address,
                    Err(reason) => {
                        tracing::error!(
                            %project,
                            reason,
                            "a workspace that has no name is left out",
                        );
                        continue;
                    }
                };
                let (directory, reason) = match text(&row, 1) {
                    Ok(None) => {
                        kept.retired.insert(address);
                        continue;
                    }
                    Ok(Some(root)) => match kept_workspace::read(address.clone(), &root) {
                        Ok(workspace) => {
                            kept.workspaces.push(workspace);
                            continue;
                        }
                        Err(error) => (kept_workspace::directory(&root), error.to_string()),
                    },
                    Err(reason) => (None, reason),
                };
                tracing::error!(
                    workspace = %address,
                    reason,
                    "the record of a workspace cannot be read",
                );
                kept.unreadable.push(UnreadableWorkspace {
                    address,
                    directory,
                    reason,
                });
            }
            let mut rows = connection
            .query(
                "SELECT address, directory, placed_at FROM workspaces_forgotten WHERE project = ?1",
                [project.to_string()],
            )
            .await
            .map_err(failed)?;
            while let Some(row) = rows.next().await.map_err(failed)? {
                let (address, directory) = (text(&row, 0), text(&row, 1));
                if let (Ok(Some(address)), Ok(Some(directory))) = (address, directory)
                    && let Ok(address) = kept_workspace::address(&address)
                    && kept.retired.contains(&address)
                    && let Ok(placed_at) = placed_at(&row, 2)
                {
                    let directory = directory.into();
                    let clone = ForgottenClone {
                        directory,
                        placed_at,
                    };
                    kept.forgotten.insert(address, clone);
                }
            }
            Ok(kept)
        });
        done.await.map_err(failed)?
    }

    async fn save(&self, workspace: &Workspace) -> Result<(), WorkspaceStoreError> {
        let root = kept_workspace::write(workspace).map_err(failed)?;
        let address = workspace.parts().address.clone();
        let done = self.database.write(async move |connection| {
            connection
                .execute(
                    "INSERT INTO workspaces (address, project, root) VALUES (?1, ?2, ?3) \
                     ON CONFLICT(address) DO UPDATE SET root = excluded.root",
                    [address.to_string(), address.project.to_string(), root],
                )
                .await
                .map_err(failed)?;
            Ok(())
        });
        done.await.map_err(failed)?
    }

    async fn remove(&self, address: &WorkspaceAddress) -> Result<(), WorkspaceStoreError> {
        self.let_go(address, LeavesBehind::ItsName).await
    }

    async fn withdraw(&self, address: &WorkspaceAddress) -> Result<(), WorkspaceStoreError> {
        self.let_go(address, LeavesBehind::Nothing).await
    }

    async fn forget(
        &self,
        address: &WorkspaceAddress,
        clone: &ForgottenClone,
    ) -> Result<(), WorkspaceStoreError> {
        let left = match clone.directory.to_str() {
            Some(directory) => LeavesBehind::ItsNameFor {
                directory: directory.to_owned(),
                placed_at: clone.placed_at,
            },
            None => LeavesBehind::ItsName,
        };
        self.let_go(address, left).await
    }
}

/// What stays of a workspace whose record goes.
enum LeavesBehind {
    /// It is as if there was none.
    Nothing,
    /// No other gets its name.
    ItsName,
    /// None does but the clone in `directory`, which is the workspace again then.
    ItsNameFor {
        directory: String,
        placed_at: Option<DateTime<Utc>>,
    },
}

impl SqliteWorkspaceStore {
    /// Lets go of the workspace at `address`, and of how its panes are laid out: of both or of neither.
    async fn let_go(
        &self,
        address: &WorkspaceAddress,
        left: LeavesBehind,
    ) -> Result<(), WorkspaceStoreError> {
        let address = address.clone();
        let done = self.database.write(async move |connection| {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .map_err(failed)?;
            let gone = let_go(&transaction, &address, left).await;
            let ended = match gone {
                Ok(()) => transaction.commit().await,
                Err(_) => transaction.rollback().await,
            };
            gone.and(ended.map_err(failed))
        });
        done.await.map_err(failed)?
    }
}

/// The statements of [`SqliteWorkspaceStore::let_go`], in the transaction that `connection` is.
async fn let_go(
    connection: &Connection,
    address: &WorkspaceAddress,
    left: LeavesBehind,
) -> Result<(), WorkspaceStoreError> {
    let (name, project) = (address.to_string(), address.project.to_string());
    let run = async |statement: &str, values: Vec<String>| {
        let done = connection.execute(statement, values).await;
        done.map(drop).map_err(failed)
    };
    run(
        "DELETE FROM workspace_layouts WHERE address = ?1",
        vec![name.clone()],
    )
    .await?;
    match left {
        LeavesBehind::Nothing => {
            return run("DELETE FROM workspaces WHERE address = ?1", vec![name]).await;
        }
        LeavesBehind::ItsName => {
            run(
                "DELETE FROM workspaces_forgotten WHERE address = ?1",
                vec![name.clone()],
            )
            .await?;
        }
        LeavesBehind::ItsNameFor {
            directory,
            placed_at,
        } => {
            let placed_at = placed_at.map(|it| it.to_rfc3339());
            connection
                .execute(
                    "INSERT INTO workspaces_forgotten (address, project, directory, placed_at) \
                     VALUES (?1, ?2, ?3, ?4) ON CONFLICT(address) DO UPDATE \
                     SET directory = excluded.directory, placed_at = excluded.placed_at",
                    (name.as_str(), project.as_str(), directory, placed_at),
                )
                .await
                .map_err(failed)?;
        }
    }
    run(
        "INSERT INTO workspaces (address, project, root) VALUES (?1, ?2, NULL) \
         ON CONFLICT(address) DO UPDATE SET root = NULL",
        vec![name, project],
    )
    .await
}

/// When a workspace was placed, as the column `index` of `row` says, or none where nothing says it.
fn placed_at(row: &Row, index: usize) -> Result<Option<DateTime<Utc>>, String> {
    let said = text(row, index)?;
    let said = said.map(|it| DateTime::parse_from_rfc3339(&it));
    let said = said.transpose().map_err(|error| error.to_string())?;
    Ok(said.map(|it| it.to_utc()))
}

/// The text in the column `index` of `row`, or none where the column holds nothing.
fn text(row: &Row, index: usize) -> Result<Option<String>, String> {
    let value = row.get_value(index).map_err(|error| error.to_string())?;
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_text()
        .cloned()
        .map(Some)
        .ok_or_else(|| "a workspace is kept as no text".to_owned())
}

#[cfg(test)]
mod tests {
    use komrade_workspaces::WorkspaceStores;

    use super::*;
    use crate::connection::tests::while_the_disk_stands_still;
    use crate::{SqliteArchive, schema};

    #[tokio::test]
    async fn no_read_and_no_save_of_a_workspace_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.workspaces();
        let database = &store.database;
        let main = kept_workspace::address("kp/main").expect("an address");
        let document = r#"{"finalizers":["komrade.io/worktrees"],"title":"main","placement":"anywhere",
            "machine":"laptop","directory":"main","layout":"holds-worktrees","repositories":[]}"#;
        let workspace = kept_workspace::read(main.clone(), document).expect("it reads");
        let clone = ForgottenClone {
            directory: "/git/kp/main".into(),
            placed_at: None,
        };
        let saved = while_the_disk_stands_still(database, store.save(&workspace)).await;
        assert_eq!(saved, Ok(()));
        let loaded = while_the_disk_stands_still(database, store.load(&main.project)).await;
        assert_eq!(loaded.map(|it| it.workspaces), Ok(vec![workspace]));
        let forgotten = while_the_disk_stands_still(database, store.forget(&main, &clone)).await;
        assert_eq!(forgotten, Ok(()));
        let removed = while_the_disk_stands_still(database, store.remove(&main)).await;
        assert_eq!(removed, Ok(()));
        let withdrawn = while_the_disk_stands_still(database, store.withdraw(&main)).await;
        assert_eq!(withdrawn, Ok(()));
    }

    #[tokio::test]
    async fn a_row_that_is_no_workspace_is_said_with_its_address_and_holds_up_no_other() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.workspaces();
        let kp = ProjectName::new("kp").expect("a project name");
        let write = async |address: &str, root: Option<&str>| {
            let connection = store.database.connect().expect("a connection");
            connection
                .execute(
                    "INSERT INTO workspaces (address, project, root) VALUES (?1, ?2, ?3)",
                    (address, "kp", root),
                )
                .await
                .expect("the row is written");
        };
        write("kp/main", Some("not a document")).await;
        write("kp/authz", Some(r#"{ "directory": "0.19/feat_authz" }"#)).await;
        write("not an address", Some("{}")).await;
        write("kp/old", None).await;

        let loaded = store.load(&kp).await.expect("the others are loaded");
        let [authz, main] = loaded.unreadable.as_slice() else {
            panic!("two cannot be read: {loaded:?}");
        };
        store.remove(&main.address).await.expect("removed");
        let after = store.load(&kp).await.expect("loaded again");

        assert_eq!(main.address.to_string(), "kp/main");
        assert_eq!(main.directory, None);
        let kept = authz.directory.as_ref().map(ToString::to_string);
        assert_eq!(kept.as_deref(), Some("0.19/feat_authz"));
        assert!(!authz.reason.is_empty());
        assert_eq!(loaded.retired.len(), 1);
        assert_eq!(after.unreadable, std::slice::from_ref(authz));
        assert!(after.retired.contains(&main.address));
    }

    #[tokio::test]
    async fn a_row_whose_repositories_do_not_fit_together_is_said_with_why_and_stays_as_it_is() {
        for (third, why) in [
            (
                "github.com/Acme/Platform",
                "the repository `github.com/acme/platform` is in it twice",
            ),
            (
                "github.com/tom/platform",
                "two of its repositories would have one directory, called `platform`",
            ),
        ] {
            cannot_be_read(third, why).await;
        }
    }

    /// A row that touches the platform, the docs and `third` cannot be read, because of `why`.
    async fn cannot_be_read(third: &str, why: &str) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.workspaces();
        let kp = ProjectName::new("kp").expect("a project name");
        let kept = r#"{"finalizers":["komrade.io/worktrees"],"title":"authz","placement":"anywhere",
            "machine":"laptop","directory":"0.19/feat_authz","layout":"holds-worktrees","repositories":[
            {"repository":"github.com/acme/platform","branches":["feat/authz"]},
            {"repository":"github.com/acme/docs","branches":["feat/authz"]},
            {"repository":"THIRD","branches":["feat/users"]}]}"#;
        let kept = kept.replace("THIRD", third);
        let connection = store.database.connect().expect("a connection");
        let row = "INSERT INTO workspaces (address, project, root) VALUES ('kp/authz', 'kp', ?1)";
        connection
            .execute(row, [kept.as_str()])
            .await
            .expect("written");

        let loaded = store.load(&kp).await.expect("loaded");

        let [authz] = loaded.unreadable.as_slice() else {
            panic!("it cannot be read: {loaded:?}");
        };
        assert_eq!(authz.address.to_string(), "kp/authz");
        let below = authz.directory.as_ref().map(ToString::to_string);
        assert_eq!(below.as_deref(), Some("0.19/feat_authz"));
        assert!(authz.reason.contains(why), "{}", authz.reason);
        assert!(loaded.workspaces.is_empty() && loaded.retired.is_empty());
        let roots = "SELECT root FROM workspaces";
        let mut rows = connection.query(roots, ()).await.expect("asked");
        let row = rows.next().await.expect("a row").expect("a row");
        assert_eq!(text(&row, 0), Ok(Some(kept)));
    }

    #[tokio::test]
    async fn a_database_of_before_directories_were_kept_opens_with_its_workspaces() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("archive.db");
        let text = path.to_str().expect("a path");
        let document = r#"{
            "finalizers": ["komrade.io/worktrees"],
            "title": "main",
            "placement": { "machine": "laptop" },
            "machine": "laptop",
            "directory": "main",
            "layout": "is-worktree",
            "repositories": [{ "repository": "github.com/acme/platform", "branches": ["main"] }]
        }"#;
        {
            let before = turso::Builder::new_local(text)
                .build()
                .await
                .expect("a database");
            let connection = before.connect().expect("a connection");
            connection
                .execute(schema::WORKSPACES, ())
                .await
                .expect("the table is made");
            for (address, root) in [("kp/main", Some(document)), ("kp/old", None)] {
                connection
                    .execute(
                        "INSERT INTO workspaces (address, project, root) VALUES (?1, 'kp', ?2)",
                        (address, root),
                    )
                    .await
                    .expect("the row is written");
            }
        }
        let main = kept_workspace::address("kp/main").expect("an address");
        let old = kept_workspace::address("kp/old").expect("an address");

        let archive = SqliteArchive::open(&path).await.expect("the archive opens");
        let store = archive.workspaces();
        let kp = ProjectName::new("kp").expect("a project name");
        let kept = store.load(&kp).await.expect("loaded");
        let clone = ForgottenClone {
            directory: "/git/kp/main".into(),
            placed_at: DateTime::from_timestamp(1_800_000_000, 120_000_000),
        };
        store.forget(&main, &clone).await.expect("forgotten");
        let after = store.load(&kp).await.expect("loaded again");

        let expected = KeptWorkspaces {
            workspaces: vec![kept_workspace::read(main.clone(), document).expect("it reads")],
            retired: [old].into(),
            ..KeptWorkspaces::default()
        };
        assert_eq!(kept, expected);
        assert_eq!(after.forgotten, [(main, clone)].into());
    }

    #[tokio::test]
    async fn forgetting_that_fails_leaves_the_workspace_and_is_done_when_it_is_tried_again() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.workspaces();
        let kp = ProjectName::new("kp").expect("a project name");
        let main: WorkspaceAddress = kept_workspace::address("kp/main").expect("an address");
        let connection = store.database.connect().expect("a connection");
        connection
            .execute(
                "INSERT INTO workspaces (address, project, root) VALUES ('kp/main', 'kp', '{}')",
                (),
            )
            .await
            .expect("the row is written");

        connection
            .execute("DROP TABLE workspaces_forgotten", ())
            .await
            .expect("dropped");
        let clone = ForgottenClone {
            directory: "/git/kp/main".into(),
            placed_at: None,
        };
        let not_kept = store.forget(&main, &clone).await;
        for statement in [
            schema::WORKSPACES_FORGOTTEN,
            schema::WORKSPACES_FORGOTTEN_PLACED_AT,
        ] {
            let made = connection.execute(statement, ()).await;
            made.expect("made again");
        }
        let after_the_failure = store.load(&kp).await.expect("loaded");
        let forgotten = store.forget(&main, &clone).await;
        let after = store.load(&kp).await.expect("loaded");

        let kept = after_the_failure;
        assert_eq!(kept.unreadable.len(), 1, "its record is still there");
        assert!(kept.retired.is_empty());
        assert!(kept.forgotten.is_empty());
        assert!(not_kept.is_err());
        assert_eq!(forgotten, Ok(()));
        assert_eq!(after.forgotten, [(main, clone)].into());
    }
}
