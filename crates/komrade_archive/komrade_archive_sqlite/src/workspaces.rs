//! The workspaces of each factory, in the table `workspaces`: one row for each address that was ever used.

use komrade_kernel::{FactoryName, WorkspaceAddress};
use komrade_workspaces::{KeptWorkspaces, Workspace, WorkspaceStore, WorkspaceStoreError};
use turso::{Database, Row};

use crate::kept_workspace;

/// The table of this store: the document of each workspace under its address, and none where one was removed.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS workspaces (
    address TEXT PRIMARY KEY,
    factory TEXT NOT NULL,
    root TEXT
)";

/// [`WorkspaceStore`] in the database of the archive: one row for each workspace.
///
/// A save replaces its row whole, in one statement. A removed workspace leaves its row with no document, so its
/// address is never handed out again.
/// A row that this build cannot read is an error, and is never left out: its name would be free again.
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
            let address = text(&row, 0)?.ok_or_else(|| failed("a workspace has no address"))?;
            let address = kept_workspace::address(&address).map_err(failed)?;
            match text(&row, 1)? {
                Some(root) => kept
                    .workspaces
                    .push(kept_workspace::read(address, &root).map_err(failed)?),
                None => {
                    kept.retired.insert(address);
                }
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
}

/// The text in the column `index` of `row`, or none where the column holds nothing.
fn text(row: &Row, index: usize) -> Result<Option<String>, WorkspaceStoreError> {
    let value = row.get_value(index).map_err(failed)?;
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_text()
        .cloned()
        .map(Some)
        .ok_or_else(|| failed("a workspace is kept as no text"))
}

#[cfg(test)]
mod tests {
    use komrade_workspaces::WorkspaceStores;

    use super::*;
    use crate::SqliteArchive;

    #[tokio::test]
    async fn a_row_that_is_no_workspace_is_an_error_and_is_not_left_out() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.workspaces();
        store
            .database
            .connect()
            .expect("a connection")
            .execute(
                "INSERT INTO workspaces (address, factory, root) VALUES (?1, ?2, ?3)",
                ["kp/main", "kp", "not a document"],
            )
            .await
            .expect("the row is written");

        let loaded = store
            .load(&FactoryName::new("kp").expect("a factory name"))
            .await;

        assert!(loaded.is_err(), "{loaded:?}");
    }
}
