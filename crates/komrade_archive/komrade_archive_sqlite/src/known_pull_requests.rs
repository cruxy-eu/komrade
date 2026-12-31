//! What each forge last said, in the table `review_known_pull_requests`: one row for each root.

use exn::{OptionExt, Result, ResultExt};
use komrade_review::{
    ForgeHost, KnownPullRequests, KnownPullRequestsStore, KnownPullRequestsStoreError,
};
use turso::Row;

use crate::connection::SharedDatabase;
use crate::kept;

/// [`KnownPullRequestsStore`] in the database of the archive: what each forge last said, one row for each forge.
///
/// A root is one row, so a save replaces it whole in one statement.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteKnownPullRequestsStore {
    database: SharedDatabase,
}

impl SqliteKnownPullRequestsStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

impl KnownPullRequestsStore for SqliteKnownPullRequestsStore {
    /// A row that is no root that this build reads is left out, and logged: its forge says it again,
    /// and the delivery replaces the row.
    async fn load(&self) -> Result<Vec<KnownPullRequests>, KnownPullRequestsStoreError> {
        let failed = || KnownPullRequestsStoreError::Failed;
        let done = self.database.read(async move |connection| {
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
                        tracing::warn!(
                            %host,
                            error = ?error,
                            "what was kept of a forge is left out",
                        );
                    }
                }
            }
            Ok(known)
        });
        done.await.or_raise(failed)?
    }

    async fn save(&self, known: &KnownPullRequests) -> Result<(), KnownPullRequestsStoreError> {
        let failed = || KnownPullRequestsStoreError::Failed;
        let root = kept::write(known).or_raise(failed)?;
        let host = known.host().as_str().to_owned();
        let done = self.database.write(async move |connection| {
            connection
                .execute(
                    "INSERT INTO review_known_pull_requests (host, root) VALUES (?1, ?2) \
                     ON CONFLICT(host) DO UPDATE SET root = excluded.root",
                    [host, root],
                )
                .await
                .or_raise(failed)?;
            Ok(())
        });
        done.await.or_raise(failed)?
    }

    async fn remove(&self, host: &ForgeHost) -> Result<(), KnownPullRequestsStoreError> {
        let failed = || KnownPullRequestsStoreError::Failed;
        let host = host.as_str().to_owned();
        let done = self.database.write(async move |connection| {
            connection
                .execute(
                    "DELETE FROM review_known_pull_requests WHERE host = ?1",
                    [host],
                )
                .await
                .or_raise(failed)?;
            Ok(())
        });
        done.await.or_raise(failed)?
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
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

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
    async fn no_read_and_no_save_of_what_forges_said_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.known_pull_requests();
        let database = &store.database;
        let known = known(FORGE);
        let saved = while_the_disk_stands_still(database, store.save(&known)).await;
        assert!(saved.is_ok());
        let loaded = while_the_disk_stands_still(database, store.load()).await;
        assert_eq!(loaded.expect("loaded"), std::slice::from_ref(&known));
        let removed = while_the_disk_stands_still(database, store.remove(known.host())).await;
        assert!(removed.is_ok());
    }

    #[tokio::test]
    async fn a_row_that_is_no_root_is_left_out_until_its_forge_is_saved_again() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.known_pull_requests();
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
