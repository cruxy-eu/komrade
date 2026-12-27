//! The workspaces of each project, in the table `workspaces`: one row for each address that was ever used.

use std::path::Path;

use komrade_kernel::{ProjectName, WorkspaceAddress};
use komrade_workspaces::{
    KeptWorkspaces, UnreadableWorkspace, Workspace, WorkspaceStore, WorkspaceStoreError,
};
use turso::{Database, Row};

use crate::kept_workspace;

/// The table of this store: the document of each workspace under its address, and none where one was removed.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS workspaces (
    address TEXT PRIMARY KEY,
    project TEXT NOT NULL,
    root TEXT
)";

/// The directory of each workspace that was forgotten and stayed on the disk. A row counts only while the one of its
/// address in `workspaces` holds nothing.
pub(crate) const FORGOTTEN_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS workspaces_forgotten (
    address TEXT PRIMARY KEY,
    project TEXT NOT NULL,
    directory TEXT NOT NULL
)";

/// [`WorkspaceStore`] in the database of the archive: one row for each workspace.
///
/// A save replaces its row whole, in one statement. A removed workspace leaves its row with no document, so its
/// address is never handed out again. One that was only forgotten leaves its directory too, in a table of its own.
/// A row that this build cannot read stays as it is, and is said by its address with why: the others are not held up,
/// and its name is not free again. Removing it empties it as any other.
/// One whose address is none is left out and logged, because no workspace could have that name.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteWorkspaceStore {
    database: Database,
}

impl SqliteWorkspaceStore {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }

    /// Empties the row of `address`, whose name stays taken.
    async fn retire(&self, address: &WorkspaceAddress) -> Result<(), WorkspaceStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        connection
            .execute(
                "INSERT INTO workspaces (address, project, root) VALUES (?1, ?2, NULL) \
                 ON CONFLICT(address) DO UPDATE SET root = NULL",
                [address.to_string(), address.project.to_string()],
            )
            .await
            .map_err(failed)?;
        Ok(())
    }

    /// Keeps that `address` may be used again for `directory`, once its own row is empty.
    async fn keep_directory(
        &self,
        address: &WorkspaceAddress,
        directory: &str,
    ) -> Result<(), WorkspaceStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        connection
            .execute(
                "INSERT INTO workspaces_forgotten (address, project, directory) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(address) DO UPDATE SET directory = excluded.directory",
                [
                    address.to_string(),
                    address.project.to_string(),
                    directory.to_owned(),
                ],
            )
            .await
            .map_err(failed)?;
        Ok(())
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
        let connection = self.database.connect().map_err(failed)?;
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
        let connection = self.database.connect().map_err(failed)?;
        // First, so that a removal that is cut off never leaves the name to a directory.
        connection
            .execute(
                "DELETE FROM workspaces_forgotten WHERE address = ?1",
                [address.to_string()],
            )
            .await
            .map_err(failed)?;
        self.retire(address).await
    }

    async fn withdraw(&self, address: &WorkspaceAddress) -> Result<(), WorkspaceStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        connection
            .execute(
                "DELETE FROM workspaces WHERE address = ?1",
                [address.to_string()],
            )
            .await
            .map_err(failed)?;
        Ok(())
    }

    async fn forget(
        &self,
        address: &WorkspaceAddress,
        directory: &Path,
    ) -> Result<(), WorkspaceStoreError> {
        let Some(directory) = directory.to_str() else {
            return self.remove(address).await;
        };
        // First, so that one that is cut off leaves the workspace as it was: this row counts for nothing until then.
        self.keep_directory(address, directory).await?;
        self.retire(address).await
    }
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
    use crate::SqliteArchive;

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
                .execute(SCHEMA, ())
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
    async fn forgetting_that_is_cut_off_leaves_the_workspace_or_its_name_with_its_directory() {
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

        store
            .keep_directory(&main, "/git/kp/main")
            .await
            .expect("kept");
        let cut_off = store.load(&kp).await.expect("loaded");
        connection
            .execute("DROP TABLE workspaces_forgotten", ())
            .await
            .expect("dropped");
        let not_kept = store.forget(&main, Path::new("/git/kp/main")).await;
        connection
            .execute(FORGOTTEN_SCHEMA, ())
            .await
            .expect("made again");
        let after_the_failure = store.load(&kp).await.expect("loaded");
        let forgotten = store.forget(&main, Path::new("/git/kp/main")).await;
        let after = store.load(&kp).await.expect("loaded");

        for kept in [cut_off, after_the_failure] {
            assert_eq!(kept.unreadable.len(), 1, "its record is still there");
            assert!(kept.retired.is_empty());
            assert!(kept.forgotten.is_empty());
        }
        assert!(not_kept.is_err());
        assert_eq!(forgotten, Ok(()));
        assert_eq!(after.forgotten, [(main, "/git/kp/main".into())].into());
    }
}
