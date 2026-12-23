//! The workspaces of each factory, in the table `workspaces`: one row for each address that was ever used.

use std::path::Path;

use komrade_kernel::{FactoryName, WorkspaceAddress};
use komrade_workspaces::{
    KeptWorkspaces, UnreadableWorkspace, Workspace, WorkspaceStore, WorkspaceStoreError,
};
use turso::{Database, Row};

use crate::kept_workspace;

/// The table of this store: the document of each workspace under its address, and none where one was removed.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS workspaces (
    address TEXT PRIMARY KEY,
    factory TEXT NOT NULL,
    root TEXT
)";

/// The directory of each workspace that was forgotten and stayed on the disk. A row counts only while the one of its
/// address in `workspaces` holds nothing.
pub(crate) const FORGOTTEN_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS workspaces_forgotten (
    address TEXT PRIMARY KEY,
    factory TEXT NOT NULL,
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
}

fn failed(reason: impl ToString) -> WorkspaceStoreError {
    WorkspaceStoreError {
        reason: reason.to_string(),
    }
}

impl WorkspaceStore for SqliteWorkspaceStore {
    async fn load(&self, factory: &FactoryName) -> Result<KeptWorkspaces, WorkspaceStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let mut rows = connection
            .query(
                "SELECT address, root FROM workspaces WHERE factory = ?1 ORDER BY address",
                [factory.to_string()],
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
                    tracing::error!(%factory, reason, "a workspace that has no name is left out");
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
                "SELECT address, directory FROM workspaces_forgotten WHERE factory = ?1",
                [factory.to_string()],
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
                "INSERT INTO workspaces (address, factory, root) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(address) DO UPDATE SET root = excluded.root",
                [
                    workspace.address.to_string(),
                    workspace.address.factory.to_string(),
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
        connection
            .execute(
                "INSERT INTO workspaces (address, factory, root) VALUES (?1, ?2, NULL) \
                 ON CONFLICT(address) DO UPDATE SET root = NULL",
                [address.to_string(), address.factory.to_string()],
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
        self.remove(address).await?;
        let Some(directory) = directory.to_str() else {
            return Ok(());
        };
        let connection = self.database.connect().map_err(failed)?;
        connection
            .execute(
                "INSERT INTO workspaces_forgotten (address, factory, directory) VALUES (?1, ?2, ?3)",
                [
                    address.to_string(),
                    address.factory.to_string(),
                    directory.to_owned(),
                ],
            )
            .await
            .map_err(failed)?;
        Ok(())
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
        let kp = FactoryName::new("kp").expect("a factory name");
        let write = async |address: &str, root: Option<&str>| {
            let connection = store.database.connect().expect("a connection");
            connection
                .execute(
                    "INSERT INTO workspaces (address, factory, root) VALUES (?1, ?2, ?3)",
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
}
