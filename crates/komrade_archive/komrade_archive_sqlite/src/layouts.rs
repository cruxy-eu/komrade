//! How the panes of each workspace are laid out, in the table `workspace_layouts`: one row for each that I laid out.

use komrade_workspaces::{LayoutStore, LayoutStoreError, PaneLayout};

use crate::connection::SharedDatabase;
use crate::kept_layout::ReadLayout;
use crate::{kept_layout, kept_workspace};

/// [`LayoutStore`] in the database of the archive: one row for each layout, in a table next to that of the workspaces.
///
/// A row that this build cannot read is left out and logged, and stays as it is until its workspace has another layout.
/// A tab of a kind that it does not know is left out alone, and is lost once that layout is saved.
/// The rows go with those of the workspaces, which the store of those does. A clone is the same store.
#[derive(Clone)]
pub struct SqliteLayoutStore {
    database: SharedDatabase,
}

impl SqliteLayoutStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(reason: impl ToString) -> LayoutStoreError {
    LayoutStoreError {
        reason: reason.to_string(),
    }
}

impl LayoutStore for SqliteLayoutStore {
    async fn load(&self) -> Result<Vec<PaneLayout>, LayoutStoreError> {
        let done = self.database.read(async move |connection| {
            let mut rows = connection
                .query("SELECT address, root FROM workspace_layouts", ())
                .await
                .map_err(failed)?;
            let mut layouts = Vec::new();
            while let Some(row) = rows.next().await.map_err(failed)? {
                let (address, root) = match (row.get::<String>(0), row.get::<String>(1)) {
                    (Ok(address), Ok(root)) => (address, root),
                    (Err(error), _) | (_, Err(error)) => {
                        tracing::error!(
                            %error,
                            "a layout of panes is kept as no text, and is left out",
                        );
                        continue;
                    }
                };
                let layout = kept_workspace::address(&address)
                    .map_err(|error| error.to_string())
                    .and_then(|workspace| {
                        kept_layout::read(workspace, &root).map_err(|error| error.to_string())
                    });
                match layout {
                    Ok(ReadLayout { layout, left_out }) => {
                        if left_out > 0 {
                            tracing::warn!(
                                workspace = address,
                                left_out,
                                "tabs of a kind that a later komrade kept are left out"
                            );
                        }
                        layouts.push(layout);
                    }
                    Err(reason) => {
                        tracing::error!(
                            workspace = address,
                            reason,
                            "its panes are laid out as those of a new one"
                        );
                    }
                }
            }
            Ok(layouts)
        });
        done.await.map_err(failed)?
    }

    async fn save(&self, layout: &PaneLayout) -> Result<(), LayoutStoreError> {
        let root = kept_layout::write(layout).map_err(failed)?;
        let address = layout.workspace().to_string();
        let done = self.database.write(async move |connection| {
            // No other writes until this is done, so the workspace is there until its layout is written too.
            let is_kept = {
                let mut rows = connection
                    .query(
                        "SELECT 1 FROM workspaces WHERE address = ?1 AND root IS NOT NULL",
                        [address.clone()],
                    )
                    .await
                    .map_err(failed)?;
                rows.next().await.map_err(failed)?.is_some()
            };
            if !is_kept {
                return Ok(());
            }
            connection
                .execute(
                    "INSERT INTO workspace_layouts (address, root) VALUES (?1, ?2) \
                     ON CONFLICT(address) DO UPDATE SET root = excluded.root",
                    [address, root],
                )
                .await
                .map_err(failed)?;
            Ok(())
        });
        done.await.map_err(failed)?
    }
}

#[cfg(test)]
mod tests {
    use komrade_kernel::WorkspaceAddress;
    use komrade_workspaces::{WorkspaceStore, WorkspaceStores};

    use super::*;
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

    async fn write(store: &SqliteLayoutStore, statement: &str) {
        let connection = store.database.connect().expect("a connection");
        connection.execute(statement, ()).await.expect("written");
    }

    async fn root_of_main(store: &SqliteLayoutStore) -> Option<String> {
        let connection = store.database.connect().expect("a connection");
        let query = "SELECT root FROM workspace_layouts WHERE address = 'kp/main'";
        let mut rows = connection.query(query, ()).await.expect("an answer");
        let row = rows.next().await.expect("read")?;
        Some(row.get(0).expect("text"))
    }

    async fn archive() -> (tempfile::TempDir, SqliteArchive) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        for statement in [
            "INSERT INTO workspaces (address, project, root) VALUES ('kp/main', 'kp', '{}')",
            "INSERT INTO workspace_layouts (address, root) VALUES ('kp/main', 'of a later komrade')",
        ] {
            write(archive.layouts(), statement).await;
        }
        (directory, archive)
    }

    #[tokio::test]
    async fn no_read_and_no_save_of_a_layout_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.layouts();
        let database = &store.database;
        write(
            store,
            "INSERT INTO workspaces (address, project, root) VALUES ('kp/main', 'kp', '{}')",
        )
        .await;
        let main: WorkspaceAddress = "kp/main".parse().expect("an address");
        let layout = PaneLayout::new(main);
        let saved = while_the_disk_stands_still(database, store.save(&layout)).await;
        assert_eq!(saved, Ok(()));
        let loaded = while_the_disk_stands_still(database, store.load()).await;
        assert_eq!(loaded, Ok(vec![layout]));
    }

    #[tokio::test]
    async fn a_layout_that_cannot_be_read_stays_until_there_is_another() {
        let (_directory, archive) = archive().await;
        let store = archive.layouts();
        let main: WorkspaceAddress = "kp/main".parse().expect("an address");
        let layout = PaneLayout::new(main);

        let loaded = store.load().await;
        let after_a_look = root_of_main(store).await;
        store.save(&layout).await.expect("saved");

        assert_eq!(loaded, Ok(vec![]));
        assert_eq!(after_a_look.as_deref(), Some("of a later komrade"));
        assert_eq!(store.load().await, Ok(vec![layout]));
    }

    #[tokio::test]
    async fn a_removal_that_fails_leaves_the_workspace_with_its_layout() {
        let (_directory, archive) = archive().await;
        let store = archive.layouts();
        let main: WorkspaceAddress = "kp/main".parse().expect("an address");
        write(store, "DROP TABLE workspaces").await;

        let removed = archive.workspaces().remove(&main).await;

        assert!(removed.is_err(), "{removed:?}");
        assert!(root_of_main(store).await.is_some());
    }
}
