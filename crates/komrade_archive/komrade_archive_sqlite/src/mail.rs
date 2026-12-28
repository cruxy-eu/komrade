//! The mail of a daemon, in the tables `mail_book`, `mail_messages` and `mailboxes`.

use std::collections::BTreeSet;
use std::num::NonZeroU64;

use komrade_kernel::{Address, MailMark, MessageId, SafehouseId};
use komrade_walkie_talkie::{
    Among, KeptSafehouse, ListFilter, MailBook, MailChanges, MailStore, MailStoreError, Mailbox,
    Message, NewMessage, RequestId, Safehouse,
};
use turso::transaction::TransactionBehavior;
use turso::{Connection, Row, Value};

use crate::connection::SharedDatabase;
use crate::kept_message::MessageRow;
use crate::{kept_mailbox, kept_message};

/// The `id` of the row that holds the book: a daemon has one.
const ROW: i64 = 1;

/// The columns of a [`MessageRow`], in its order.
const COLUMNS: &str = "id, safehouse, sender, recipient, request, message";

/// [`MailStore`] in the database of the archive: one row for each message and one for each mailbox.
///
/// A message is written once and never again, in one transaction with the mailbox it goes to. What this build cannot
/// read stays as it is. A clone is the same store.
#[derive(Clone)]
pub struct SqliteMailStore {
    database: SharedDatabase,
}

impl SqliteMailStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }

    /// The messages that `after` selects with `value`, in the order in which they were kept.
    async fn rows(&self, after: &str, value: &str) -> Result<Vec<MessageRow>, MailStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        rows(&connection, after, vec![value.to_owned()]).await
    }
}

fn failed(reason: impl ToString) -> MailStoreError {
    MailStoreError::Unavailable {
        reason: reason.to_string(),
    }
}

fn unreadable(what: String, reason: impl ToString) -> MailStoreError {
    MailStoreError::Unreadable {
        what,
        reason: reason.to_string(),
    }
}

fn text(row: &Row, index: usize) -> Result<String, MailStoreError> {
    let value = row.get_value(index).map_err(failed)?;
    let text = value.as_text().cloned();
    text.ok_or_else(|| failed("a column of the mail is no text"))
}

fn number(row: &Row, index: usize) -> Result<i64, MailStoreError> {
    match row.get_value(index).map_err(failed)? {
        Value::Integer(number) => Ok(number),
        _ => Err(failed("a column of the mail is no number")),
    }
}

async fn rows(
    connection: &Connection,
    after: &str,
    values: Vec<String>,
) -> Result<Vec<MessageRow>, MailStoreError> {
    let query = format!("SELECT {COLUMNS} FROM mail_messages WHERE {after} ORDER BY position");
    let mut rows = connection.query(&query, values).await.map_err(failed)?;
    let mut messages = Vec::new();
    while let Some(row) = rows.next().await.map_err(failed)? {
        messages.push(MessageRow {
            id: text(&row, 0)?,
            safehouse: text(&row, 1)?,
            sender: text(&row, 2)?,
            recipient: text(&row, 3)?,
            request: text(&row, 4)?,
            message: text(&row, 5)?,
        });
    }
    Ok(messages)
}

fn read(row: &MessageRow) -> Result<Message, MailStoreError> {
    kept_message::read(row).map_err(|error| unreadable(format!("the message `{}`", row.id), error))
}

fn safehouse_of(id: &str, rows: &[MessageRow]) -> Result<Safehouse, MailStoreError> {
    let messages = rows.iter().map(read).collect::<Result<_, _>>()?;
    let what = || format!("the safehouse `{id}`");
    Safehouse::new(messages).map_err(|error| unreadable(what(), error))
}

async fn book_of(connection: &Connection) -> Result<Option<MailBook>, MailStoreError> {
    let mut rows = connection
        .query(
            "SELECT mark, last_number FROM mail_book WHERE id = ?1",
            [ROW],
        )
        .await
        .map_err(failed)?;
    let Some(row) = rows.next().await.map_err(failed)? else {
        return Ok(None);
    };
    let what = || "the book of the mail".to_owned();
    let last = u64::try_from(number(&row, 1)?).ok();
    Ok(Some(MailBook {
        mark: MailMark::new(&text(&row, 0)?).map_err(|error| unreadable(what(), error))?,
        last: last
            .and_then(NonZeroU64::new)
            .ok_or_else(|| unreadable(what(), "its last number is none"))?,
    }))
}

impl MailStore for SqliteMailStore {
    async fn book(&self) -> Result<Option<MailBook>, MailStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        book_of(&connection).await
    }

    async fn message(&self, id: &MessageId) -> Result<Option<Message>, MailStoreError> {
        let rows = self.rows("id = ?1", &id.to_string()).await?;
        rows.first().map(read).transpose()
    }

    async fn safehouse(&self, id: &SafehouseId) -> Result<Option<Safehouse>, MailStoreError> {
        let id = id.to_string();
        let rows = self.rows("safehouse = ?1", &id).await?;
        if rows.is_empty() {
            return Ok(None);
        }
        safehouse_of(&id, &rows).map(Some)
    }

    async fn sent_with(
        &self,
        from: &Address,
        request: &RequestId,
    ) -> Result<Option<Message>, MailStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let values = vec![from.to_string(), request.to_string()];
        let rows = rows(&connection, "sender = ?1 AND request = ?2", values).await?;
        rows.first().map(read).transpose()
    }

    async fn mailbox(&self, address: &Address) -> Result<Mailbox, MailStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let mut rows = connection
            .query(
                "SELECT mailbox FROM mailboxes WHERE address = ?1",
                [address.to_string()],
            )
            .await
            .map_err(failed)?;
        let Some(row) = rows.next().await.map_err(failed)? else {
            return Ok(Mailbox::empty(address.clone()));
        };
        kept_mailbox::read(address.clone(), &text(&row, 0)?)
            .map_err(|error| unreadable(format!("the mailbox of `{address}`"), error))
    }

    /// A safehouse of which a message cannot be read is left out and logged: reading that one says why.
    async fn list(&self, filter: &ListFilter) -> Result<Vec<KeptSafehouse>, MailStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let mut listed = Vec::new();
        for id in safehouses_of(&connection, &filter.of).await? {
            if listed.len() >= filter.most {
                break;
            }
            let is_among = match &filter.among {
                Among::All => true,
                Among::Only(ids) => ids.iter().any(|it| it.to_string() == id),
            };
            if !is_among {
                continue;
            }
            let rows = rows(&connection, "safehouse = ?1", vec![id.clone()]).await?;
            match safehouse_of(&id, &rows) {
                Ok(safehouse) => listed.push(summary(&safehouse)),
                Err(error) => {
                    tracing::warn!(safehouse = id, %error, "a safehouse is left out of a list");
                }
            }
        }
        Ok(listed)
    }

    async fn save(&self, changes: &MailChanges) -> Result<(), MailStoreError> {
        let mut connection = self.database.connect_to_write().await.map_err(failed)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await
            .map_err(failed)?;
        let kept = keep(&transaction, changes).await;
        let ended = match kept {
            Ok(()) => transaction.commit().await,
            Err(_) => transaction.rollback().await,
        };
        kept.and(ended.map_err(failed))
    }
}

/// The safehouses in which `address` sent or received a message, the one with the newest message first.
async fn safehouses_of(
    connection: &Connection,
    address: &Address,
) -> Result<Vec<String>, MailStoreError> {
    let mut rows = connection
        .query(
            "SELECT safehouse, MAX(position) AS newest FROM mail_messages WHERE safehouse IN \
             (SELECT safehouse FROM mail_messages WHERE sender = ?1 \
             UNION SELECT safehouse FROM mail_messages WHERE recipient = ?1) \
             GROUP BY safehouse ORDER BY newest DESC",
            [address.to_string()],
        )
        .await
        .map_err(failed)?;
    let mut safehouses = Vec::new();
    while let Some(row) = rows.next().await.map_err(failed)? {
        safehouses.push(text(&row, 0)?);
    }
    Ok(safehouses)
}

fn summary(safehouse: &Safehouse) -> KeptSafehouse {
    let mut with = BTreeSet::new();
    let mut last_at = None;
    for message in safehouse.messages() {
        with.insert(message.from.clone());
        with.insert(message.to.clone());
        last_at = Some(message.sent_at);
    }
    KeptSafehouse {
        id: safehouse.id().clone(),
        subject: safehouse.subject().clone(),
        with,
        messages: safehouse.count(),
        last_at: last_at.expect("a safehouse has a message"),
    }
}

/// The statements of a save, in the transaction that `connection` is.
async fn keep(connection: &Connection, changes: &MailChanges) -> Result<(), MailStoreError> {
    if let Some(sent) = &changes.sent {
        keep_message(connection, sent).await?;
    }
    for mailbox in &changes.mailboxes {
        let document = kept_mailbox::write(mailbox).map_err(failed)?;
        connection
            .execute(
                "INSERT INTO mailboxes (address, mailbox) VALUES (?1, ?2) \
                 ON CONFLICT(address) DO UPDATE SET mailbox = excluded.mailbox",
                [mailbox.address().to_string(), document],
            )
            .await
            .map_err(failed)?;
    }
    Ok(())
}

async fn keep_message(connection: &Connection, sent: &NewMessage) -> Result<(), MailStoreError> {
    let NewMessage { book, message } = sent;
    if book_of(connection)
        .await?
        .is_some_and(|kept| kept.last >= book.last)
    {
        return Err(failed("the number of the message was used before"));
    }
    let position = i64::try_from(book.last.get()).map_err(failed)?;
    connection
        .execute(
            "INSERT INTO mail_book (id, mark, last_number) VALUES (?1, ?2, ?3) \
             ON CONFLICT(id) DO UPDATE SET mark = excluded.mark, last_number = excluded.last_number",
            (ROW, book.mark.to_string(), position),
        )
        .await
        .map_err(failed)?;
    let row = kept_message::write(message).map_err(failed)?;
    connection
        .execute(
            &format!(
                "INSERT INTO mail_messages (position, {COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
            ),
            (
                position,
                row.id,
                row.safehouse,
                row.sender,
                row.recipient,
                row.request,
                row.message,
            ),
        )
        .await
        .map_err(failed)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use komrade_walkie_talkie::{Body, Kind, MailStores, Subject, Writer};

    use super::*;
    use crate::SqliteArchive;

    fn note(number: u64) -> MailChanges {
        let id: MessageId = format!("msg-7f3a9c-{number}").parse().unwrap();
        let message = Message {
            safehouse: SafehouseId::opened_by(&id),
            from: "claude@kp/api".parse().unwrap(),
            by: Writer::Session,
            to: "tom".parse().unwrap(),
            kind: Kind::Note,
            subject: Subject::new("The port").unwrap(),
            body: Body::default(),
            in_reply_to: None,
            request: RequestId::new(&format!("r-{number:08}")).unwrap(),
            sent_at: chrono::DateTime::UNIX_EPOCH,
            id,
        };
        MailChanges {
            sent: Some(NewMessage {
                book: MailBook {
                    mark: message.id.mark().clone(),
                    last: message.id.number(),
                },
                message,
            }),
            mailboxes: Vec::new(),
        }
    }

    async fn write(store: &SqliteMailStore, statement: &str) {
        let connection = store.database.connect().expect("a connection");
        connection.execute(statement, ()).await.expect("written");
    }

    #[tokio::test]
    async fn mail_is_there_once_the_archive_is_opened_again() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let database = directory.path().join("archive.db");
        let archive = SqliteArchive::open(&database).await.expect("it opens");
        archive.mail().save(&note(1)).await.expect("kept");
        let book = archive.mail().book().await;
        drop(archive);

        let again = SqliteArchive::open(&database).await.expect("it opens");

        assert_eq!(again.mail().book().await, book);
        let id = "msg-7f3a9c-1".parse().unwrap();
        let message = again.mail().message(&id).await.expect("read");
        assert_eq!(message, note(1).sent.map(|it| it.message));
    }

    #[tokio::test]
    async fn what_cannot_be_read_is_an_error_and_holds_up_nothing_else() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("it opens");
        let store = archive.mail();
        for number in [1, 2] {
            store.save(&note(number)).await.expect("kept");
        }
        write(
            store,
            "UPDATE mail_messages SET message = '{}' WHERE position = 1",
        )
        .await;
        write(
            store,
            "INSERT INTO mailboxes (address, mailbox) VALUES ('tom', '{}')",
        )
        .await;
        let is_unreadable = |error: Option<MailStoreError>| {
            matches!(error, Some(MailStoreError::Unreadable { .. }))
        };

        let me: Address = "tom".parse().unwrap();
        let message = store.message(&"msg-7f3a9c-1".parse().unwrap()).await;
        let safehouse = store.safehouse(&"sh-7f3a9c-1".parse().unwrap()).await;
        let mailbox = store.mailbox(&me).await;
        let listed = store
            .list(&ListFilter {
                of: me,
                among: Among::All,
                most: 10,
            })
            .await
            .expect("it lists");

        assert!(is_unreadable(message.err()));
        assert!(is_unreadable(safehouse.err()));
        assert!(is_unreadable(mailbox.err()), "it is no empty mailbox");
        let ids: Vec<_> = listed.iter().map(|it| it.id.to_string()).collect();
        assert_eq!(ids, ["sh-7f3a9c-2"]);
    }
}
