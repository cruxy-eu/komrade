//! The marks of each change, in the table `review_change_marks`: one row for each root.

use exn::{OptionExt, Result, ResultExt};
use komrade_review::{
    BranchName, ChangeId, ChangeMarks, ChangeMarksStore, ChangeMarksStoreError, LoadedChangeMarks,
};
use turso::Row;

use crate::connection::SharedDatabase;
use crate::kept_marks;

/// [`ChangeMarksStore`] in the database of the archive: the marks of each change, one row for each change.
///
/// A root is one row, so a save replaces it whole in one statement.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteChangeMarksStore {
    database: SharedDatabase,
}

impl SqliteChangeMarksStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

impl ChangeMarksStore for SqliteChangeMarksStore {
    /// A row that is no root that this build reads is left out, and logged: the change is unread again. One that names no
    /// change either is not named, since nothing would be written over it.
    async fn load(&self) -> Result<LoadedChangeMarks, ChangeMarksStoreError> {
        let failed = || ChangeMarksStoreError::Failed;
        let done = self.database.read(async move |connection| {
            let mut rows = connection
                .query(
                    "SELECT repository, branch, root FROM review_change_marks",
                    (),
                )
                .await
                .or_raise(failed)?;
            let mut loaded = LoadedChangeMarks::default();
            while let Some(row) = rows.next().await.or_raise(failed)? {
                let (repository, branch) = (text(&row, 0)?, text(&row, 1)?);
                match kept_marks::read(&repository, &branch, &text(&row, 2)?) {
                    Ok(root) => loaded.marks.push(root),
                    Err(error) => {
                        tracing::warn!(
                            %repository,
                            %branch,
                            error = ?error,
                            "what was kept of a change is left out",
                        );
                        loaded.not_read.extend(named(&repository, &branch));
                    }
                }
            }
            Ok(loaded)
        });
        done.await.or_raise(failed)?
    }

    async fn save(&self, marks: &ChangeMarks) -> Result<(), ChangeMarksStoreError> {
        let failed = || ChangeMarksStoreError::Failed;
        let root = kept_marks::write(marks).or_raise(failed)?;
        let change = marks.change().clone();
        let done = self.database.write(async move |connection| {
            connection
            .execute(
                "INSERT INTO review_change_marks (repository, branch, root) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(repository, branch) DO UPDATE SET root = excluded.root",
                [
                    change.repository.to_string(),
                    change.branch.to_string(),
                    root,
                ],
            )
            .await
            .or_raise(failed)?;
            Ok(())
        });
        done.await.or_raise(failed)?
    }

    async fn remove(&self, change: &ChangeId) -> Result<(), ChangeMarksStoreError> {
        let failed = || ChangeMarksStoreError::Failed;
        let change = change.clone();
        let done = self.database.write(async move |connection| {
            connection
                .execute(
                    "DELETE FROM review_change_marks WHERE repository = ?1 AND branch = ?2",
                    [change.repository.to_string(), change.branch.to_string()],
                )
                .await
                .or_raise(failed)?;
            Ok(())
        });
        done.await.or_raise(failed)?
    }
}

/// The change of a row, when it is one.
fn named(repository: &str, branch: &str) -> Option<ChangeId> {
    Some(ChangeId {
        repository: repository.parse().ok()?,
        branch: BranchName::new(branch).ok()?,
    })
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
    use komrade_review::{CommitId, ReviewStores};

    use super::*;
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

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
    async fn no_read_and_no_save_of_the_marks_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.change_marks();
        let database = &store.database;
        let marks = marks("feature/one", '1');
        let saved = while_the_disk_stands_still(database, store.save(&marks)).await;
        assert!(saved.is_ok());
        let loaded = while_the_disk_stands_still(database, store.load()).await;
        assert_eq!(loaded.expect("loaded").marks, std::slice::from_ref(&marks));
        let removed = while_the_disk_stands_still(database, store.remove(marks.change())).await;
        assert!(removed.is_ok());
    }

    #[tokio::test]
    async fn the_marks_of_each_change_are_kept_until_they_are_removed_and_a_damaged_row_is_left_out()
     {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.change_marks();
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

        assert_eq!(loaded.marks, [last]);
        let three = named(WIDGETS, "feature/three").expect("a change");
        assert_eq!(loaded.not_read, [three]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn stores_that_write_at_once_wait_for_each_other() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let change = |nth: usize| ChangeId {
            repository: WIDGETS.parse().expect("a repository"),
            branch: BranchName::new(&format!("feature/{nth}")).expect("a branch"),
        };

        let saves: Vec<_> = (0..50)
            .map(|nth| {
                let (archive, change) = (archive.clone(), change(nth));
                tokio::spawn(async move {
                    let marks = ChangeMarks::new(change, None, None);
                    archive.change_marks().save(&marks).await
                })
            })
            .collect();
        for save in saves {
            save.await.expect("it runs").expect("it is saved");
        }

        let kept = archive.change_marks().load().await.expect("loaded");
        assert_eq!(kept.marks.len(), 50);
    }
}
