//! The workspaces of each project, in the table `workspaces`: one row for each address that was ever used.

use std::path::Path;

use komrade_kernel::{ProjectName, WorkspaceAddress};
use komrade_workspaces::{
    KeptWorkspaces, UnreadableWorkspace, Workspace, WorkspaceStore, WorkspaceStoreError,
};
use turso::transaction::TransactionBehavior;
use turso::{Connection, Row};

use crate::connection::SharedDatabase;
use crate::kept_workspace;

/// [`WorkspaceStore`] in the database of the archive: one row for each workspace.
///
/// A save replaces its row whole, in one statement. A removed workspace leaves its row with no document, so its
/// address is never handed out again. One that was only forgotten leaves its directory too, in a table of its own.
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
        let connection = self.database.connect().map_err(failed)?;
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
                    tracing::error!(%project, reason, "a workspace that has no name is left out");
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
            tracing::error!(workspace = %address, reason, "the record of a workspace cannot be read");
            kept.unreadable.push(UnreadableWorkspace {
                address,
                directory,
                reason,
            });
        }
        let mut rows = connection
            .query(
                "SELECT address, directory FROM workspaces_forgotten WHERE project = ?1",
                [project.to_string()],
            )
            .await
            .map_err(failed)?;
        while let Some(row) = rows.next().await.map_err(failed)? {
            let (address, directory) = (text(&row, 0), text(&row, 1));
            if let (Ok(Some(address)), Ok(Some(directory))) = (address, directory)
                && let Ok(address) = kept_workspace::address(&address)
                && kept.retired.contains(&address)
            {
                kept.forgotten.insert(address, directory.into());
            }
        }
        Ok(kept)
    }

    async fn save(&self, workspace: &Workspace) -> Result<(), WorkspaceStoreError> {
        let root = kept_workspace::write(workspace).map_err(failed)?;
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        connection
            .execute(
                "INSERT INTO workspaces (address, project, root) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(address) DO UPDATE SET root = excluded.root",
                [
                    workspace.address.to_string(),
                    workspace.address.project.to_string(),
                    root,
                ],
            )
            .await
            .map_err(failed)?;
        Ok(())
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
        directory: &Path,
    ) -> Result<(), WorkspaceStoreError> {
        let left = match directory.to_str() {
            Some(directory) => LeavesBehind::ItsNameFor { directory },
            None => LeavesBehind::ItsName,
        };
        self.let_go(address, left).await
    }
}

/// What stays of a workspace whose record goes.
#[derive(Clone, Copy)]
enum LeavesBehind<'a> {
    /// It is as if there was none.
    Nothing,
    /// No other gets its name.
    ItsName,
    /// None does but one in `directory`.
    ItsNameFor { directory: &'a str },
}

impl SqliteWorkspaceStore {
    /// Lets go of the workspace at `address`, and of how its panes are laid out: of both or of neither.
    async fn let_go(
        &self,
        address: &WorkspaceAddress,
        left: LeavesBehind<'_>,
    ) -> Result<(), WorkspaceStoreError> {
        let mut connection = self.database.connect_to_write().await.map_err(failed)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await
            .map_err(failed)?;
        let gone = let_go(&transaction, address, left).await;
        let ended = match gone {
            Ok(()) => transaction.commit().await,
            Err(_) => transaction.rollback().await,
        };
        gone.and(ended.map_err(failed))
    }
}

/// The statements of [`SqliteWorkspaceStore::let_go`], in the transaction that `connection` is.
async fn let_go(
    connection: &Connection,
    address: &WorkspaceAddress,
    left: LeavesBehind<'_>,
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
        LeavesBehind::ItsNameFor { directory } => {
            run(
                "INSERT INTO workspaces_forgotten (address, project, directory) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(address) DO UPDATE SET directory = excluded.directory",
                vec![name.clone(), project.clone(), directory.to_owned()],
            )
            .await?;
        }
    }
    run(
        "INSERT INTO workspaces (address, project, root) VALUES (?1, ?2, NULL) \
         ON CONFLICT(address) DO UPDATE SET root = NULL",
        vec![name, project],
    )
    .await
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
    use crate::{SqliteArchive, schema};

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
        let directory = Path::new("/git/kp/main");
        store.forget(&main, directory).await.expect("forgotten");
        let after = store.load(&kp).await.expect("loaded again");

        let expected = KeptWorkspaces {
            workspaces: vec![kept_workspace::read(main.clone(), document).expect("it reads")],
            retired: [old].into(),
            ..KeptWorkspaces::default()
        };
        assert_eq!(kept, expected);
        assert_eq!(after.forgotten, [(main, directory.into())].into());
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
        let not_kept = store.forget(&main, Path::new("/git/kp/main")).await;
        connection
            .execute(schema::WORKSPACES_FORGOTTEN, ())
            .await
            .expect("made again");
        let after_the_failure = store.load(&kp).await.expect("loaded");
        let forgotten = store.forget(&main, Path::new("/git/kp/main")).await;
        let after = store.load(&kp).await.expect("loaded");

        let kept = after_the_failure;
        assert_eq!(kept.unreadable.len(), 1, "its record is still there");
        assert!(kept.retired.is_empty());
        assert!(kept.forgotten.is_empty());
        assert!(not_kept.is_err());
        assert_eq!(forgotten, Ok(()));
        assert_eq!(after.forgotten, [(main, "/git/kp/main".into())].into());
    }
}
