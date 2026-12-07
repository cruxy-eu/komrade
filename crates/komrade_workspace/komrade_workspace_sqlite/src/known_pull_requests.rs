//! What each forge last said, in the table `review_known_pull_requests`: one row for each root.

use exn::{OptionExt, Result, ResultExt};
use komrade_review::{
    ForgeHost, KnownPullRequests, KnownPullRequestsStore, KnownPullRequestsStoreError,
};
use turso::{Database, Row};

use crate::kept;

/// The table of this store: the document of each root, under the host of its forge.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS review_known_pull_requests (
    host TEXT PRIMARY KEY,
    root TEXT NOT NULL
)";

/// [`KnownPullRequestsStore`] in the database of a workspace: what each forge last said, one row for each forge.
///
/// A root is one row, so a save replaces it whole in one statement.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteKnownPullRequestsStore {
    database: Database,
}

impl SqliteKnownPullRequestsStore {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }
}

impl KnownPullRequestsStore for SqliteKnownPullRequestsStore {
    /// A row that is no root that this build reads is left out, and logged: its forge says it again,
    /// and the delivery replaces the row.
    async fn load(&self) -> Result<Vec<KnownPullRequests>, KnownPullRequestsStoreError> {
        let failed = || KnownPullRequestsStoreError::Failed;
        let connection = self.database.connect().or_raise(failed)?;
        let mut rows = connection
            .query("SELECT host, root FROM review_known_pull_requests", ())
            .await
            .or_raise(failed)?;
        let mut known = Vec::new();
        while let Some(row) = rows.next().await.or_raise(failed)? {
            let host = text(&row, 0)?;
            let root = text(&row, 1)?;
            match kept::read(&host, &root) {
                Ok(root) => known.push(root),
                Err(error) => {
                    tracing::warn!(%host, error = ?error, "what was kept of a forge is left out");
                }
            }
        }
        Ok(known)
    }

    async fn save(&self, known: &KnownPullRequests) -> Result<(), KnownPullRequestsStoreError> {
        let failed = || KnownPullRequestsStoreError::Failed;
        let root = kept::write(known).or_raise(failed)?;
        let connection = self.database.connect().or_raise(failed)?;
        connection
            .execute(
                "INSERT INTO review_known_pull_requests (host, root) VALUES (?1, ?2) \
                 ON CONFLICT(host) DO UPDATE SET root = excluded.root",
                [known.host().as_str().to_owned(), root],
            )
            .await
            .or_raise(failed)?;
        Ok(())
    }

    async fn remove(&self, host: &ForgeHost) -> Result<(), KnownPullRequestsStoreError> {
        let failed = || KnownPullRequestsStoreError::Failed;
        let connection = self.database.connect().or_raise(failed)?;
        connection
            .execute(
                "DELETE FROM review_known_pull_requests WHERE host = ?1",
                [host.as_str().to_owned()],
            )
            .await
            .or_raise(failed)?;
        Ok(())
    }
}

/// The text in the column `index` of `row`.
fn text(row: &Row, index: usize) -> Result<String, KnownPullRequestsStoreError> {
    let value = row
        .get_value(index)
        .or_raise(|| KnownPullRequestsStoreError::Failed)?;
    value
        .as_text()
        .cloned()
        .ok_or_raise(|| KnownPullRequestsStoreError::Failed)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_review::{ReviewStores, SourceStatus};

    use super::*;
    use crate::SqliteWorkspace;

    const FORGE: &str = "example.com";
    const FORGE_WITH_A_DAMAGED_ROW: &str = "elsewhere.example";

    /// What the forge of `host` said when it had no pull request for me.
    fn known(host: &str) -> KnownPullRequests {
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 11, 30, 9, 2, 0)
            .single()
            .expect("a moment");
        KnownPullRequests::new(
            ForgeHost::new(host).expect("a host"),
            [],
            SourceStatus::Current { at },
        )
    }

    #[tokio::test]
    async fn a_row_that_is_no_root_is_left_out_until_its_forge_is_saved_again() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let workspace = SqliteWorkspace::open(directory.path().join("workspace.db"))
            .await
            .expect("the workspace opens");
        let store = workspace.known_pull_requests();
        store.save(&known(FORGE)).await.expect("the root is saved");
        store
            .database
            .connect()
            .expect("a connection")
            .execute(
                "INSERT INTO review_known_pull_requests (host, root) VALUES (?1, ?2)",
                [FORGE_WITH_A_DAMAGED_ROW, "not a document"],
            )
            .await
            .expect("the row is written");

        let with_the_damaged_row = store.load().await.expect("the roots load");
        store
            .save(&known(FORGE_WITH_A_DAMAGED_ROW))
            .await
            .expect("the root is saved");
        let mut saved_again = store.load().await.expect("the roots load");
        saved_again.sort_by(|one, other| one.host().cmp(other.host()));

        assert_eq!(with_the_damaged_row, [known(FORGE)]);
        assert_eq!(saved_again, [known(FORGE_WITH_A_DAMAGED_ROW), known(FORGE)]);
    }
}
