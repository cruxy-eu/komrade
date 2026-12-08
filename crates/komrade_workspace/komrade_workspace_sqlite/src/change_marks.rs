//! The marks of each change, in the table `review_change_marks`: one row for each root.

use exn::{OptionExt, Result, ResultExt};
use komrade_review::{ChangeId, ChangeMarks, ChangeMarksStore, ChangeMarksStoreError};
use turso::{Database, Row};

use crate::kept_marks;

/// The table of this store: the document of each root, under the repository and the branch of its change.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS review_change_marks (
    repository TEXT NOT NULL,
    branch TEXT NOT NULL,
    root TEXT NOT NULL,
    PRIMARY KEY (repository, branch)
)";

/// [`ChangeMarksStore`] in the database of a workspace: the marks of each change, one row for each change.
///
/// A root is one row, so a save replaces it whole in one statement.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteChangeMarksStore {
    database: Database,
}

impl SqliteChangeMarksStore {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }
}

impl ChangeMarksStore for SqliteChangeMarksStore {
    /// A row that is no root that this build reads is left out, and logged: the change is unread again.
    async fn load(&self) -> Result<Vec<ChangeMarks>, ChangeMarksStoreError> {
        let failed = || ChangeMarksStoreError::Failed;
        let connection = self.database.connect().or_raise(failed)?;
        let mut rows = connection
            .query(
                "SELECT repository, branch, root FROM review_change_marks",
                (),
            )
            .await
            .or_raise(failed)?;
        let mut marks = Vec::new();
        while let Some(row) = rows.next().await.or_raise(failed)? {
            let (repository, branch) = (text(&row, 0)?, text(&row, 1)?);
            match kept_marks::read(&repository, &branch, &text(&row, 2)?) {
                Ok(root) => marks.push(root),
                Err(error) => {
                    tracing::warn!(%repository, %branch, error = ?error, "what was kept of a change is left out");
                }
            }
        }
        Ok(marks)
    }

    async fn save(&self, marks: &ChangeMarks) -> Result<(), ChangeMarksStoreError> {
        let failed = || ChangeMarksStoreError::Failed;
        let root = kept_marks::write(marks).or_raise(failed)?;
        let connection = self.database.connect().or_raise(failed)?;
        connection
            .execute(
                "INSERT INTO review_change_marks (repository, branch, root) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(repository, branch) DO UPDATE SET root = excluded.root",
                [
                    marks.change().repository.to_string(),
                    marks.change().branch.to_string(),
                    root,
                ],
            )
            .await
            .or_raise(failed)?;
        Ok(())
    }

    async fn remove(&self, change: &ChangeId) -> Result<(), ChangeMarksStoreError> {
        let failed = || ChangeMarksStoreError::Failed;
        let connection = self.database.connect().or_raise(failed)?;
        connection
            .execute(
                "DELETE FROM review_change_marks WHERE repository = ?1 AND branch = ?2",
                [change.repository.to_string(), change.branch.to_string()],
            )
            .await
            .or_raise(failed)?;
        Ok(())
    }
}

/// The text in the column `index` of `row`.
fn text(row: &Row, index: usize) -> Result<String, ChangeMarksStoreError> {
    let value = row
        .get_value(index)
        .or_raise(|| ChangeMarksStoreError::Failed)?;
    value
        .as_text()
        .cloned()
        .ok_or_raise(|| ChangeMarksStoreError::Failed)
}

#[cfg(test)]
mod tests {
    use komrade_review::{BranchName, CommitId, ReviewStores};

    use super::*;
    use crate::SqliteWorkspace;

    const WIDGETS: &str = "example.com/acme/widgets";

    fn marks(branch: &str, read: char) -> ChangeMarks {
        let change = ChangeId {
            repository: WIDGETS.parse().expect("a repository"),
            branch: BranchName::new(branch).expect("a branch"),
        };
        let read = CommitId::new(&read.to_string().repeat(40)).expect("a commit");
        ChangeMarks::new(change, Some(read), None)
    }

    #[tokio::test]
    async fn the_marks_of_each_change_are_kept_until_they_are_removed_and_a_damaged_row_is_left_out()
     {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let workspace = SqliteWorkspace::open(directory.path().join("workspace.db"))
            .await
            .expect("the workspace opens");
        let store = workspace.change_marks();
        let (first, last, other) = (
            marks("feature/one", '1'),
            marks("feature/one", '2'),
            marks("feature/two", '1'),
        );
        store.save(&first).await.expect("saved");
        store.save(&other).await.expect("saved");
        store.save(&last).await.expect("saved");
        store.remove(other.change()).await.expect("removed");
        store
            .database
            .connect()
            .expect("a connection")
            .execute(
                "INSERT INTO review_change_marks (repository, branch, root) VALUES (?1, ?2, ?3)",
                [WIDGETS, "feature/three", "not a document"],
            )
            .await
            .expect("the row is written");

        let loaded = store.load().await.expect("the roots load");

        assert_eq!(loaded, [last]);
    }
}
