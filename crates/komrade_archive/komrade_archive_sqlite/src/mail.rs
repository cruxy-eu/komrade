//! The mail of a daemon, in the tables `mail_book`, `mail_messages` and `mailboxes`.

use std::collections::BTreeSet;
use std::num::NonZeroU64;

use komrade_kernel::{Address, AddressError, MailMark, MessageId, SafehouseId};
use komrade_walkie_talkie::{
    Body, Holder, InList, KeptAt, KeptReplies, KeptReply, KeptSafehouse, LastMessage, LastOf,
    ListFilter, ListOf, MailBook, MailChanges, MailOf, MailStore, MailStoreError, Mailbox, Message,
    MessageSummary, NewMessage, OpenToReply, Origin, Reader, RequestId, Safehouse, Scope,
    ScopePage, Since, Writer,
};
use turso::transaction::TransactionBehavior;
use turso::{Connection, Row, Value};

use crate::connection::{SharedDatabase, damage};
use crate::kept_message::{MessageRow, SummaryRow};
use crate::{kept_mailbox, kept_message};

/// The `id` of the row that holds the book: a daemon has one.
const ROW: i64 = 1;

/// The columns of a [`MessageRow`], in its order.
const COLUMNS: &str = "id, safehouse, sender, message, writer, recipient, holder, request, body";

/// The columns of a [`SummaryRow`], in its order, which are the first ones of [`COLUMNS`].
const SUMMARY_COLUMNS: &str = "id, safehouse, sender, message, writer";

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

    async fn read<T: Send + 'static>(
        &self,
        work: impl AsyncFnOnce(&mut Connection) -> Result<T, MailStoreError> + Send + 'static,
    ) -> Result<T, MailStoreError> {
        self.database.read(work).await.map_err(failed)?
    }

    /// The messages that `after` selects with `value`, in the order in which they were kept.
    async fn rows(
        &self,
        after: &'static str,
        value: String,
    ) -> Result<Vec<FoundRow>, MailStoreError> {
        self.read(async move |connection| rows(connection, after, vec![value]).await)
            .await
    }
}

fn unavailable(reason: impl ToString) -> MailStoreError {
    MailStoreError::Unavailable {
        reason: reason.to_string(),
    }
}

fn failed(error: turso::Error) -> MailStoreError {
    match damage(&error) {
        Some(reason) => unreadable("the mail".to_owned(), reason),
        None => unavailable(error),
    }
}

fn unreadable(what: String, reason: impl ToString) -> MailStoreError {
    MailStoreError::Unreadable {
        what,
        reason: reason.to_string(),
    }
}

/// A row of a message, whose columns may be damaged one by one.
struct FoundRow {
    /// The message, for an error.
    what: String,
    /// Who sent and who received it, as far as that can be read.
    ends: Vec<Holder>,
    safehouse: Option<String>,
    /// Nothing when a column of it is no text.
    row: Option<MessageRow>,
}

impl FoundRow {
    fn new(columns: Vec<Option<String>>) -> Self {
        let column = |at: usize| columns.get(at).cloned().flatten();
        let ends = [column(4), column(6)].into_iter().flatten();
        Self {
            what: the_message(column(0)),
            ends: ends
                .filter_map(|it| kept_message::read_holder(&it))
                .collect(),
            safehouse: column(1),
            row: message_row(columns),
        }
    }

    fn read(&self) -> Result<Message, MailStoreError> {
        let row = self.row.as_ref().ok_or_else(|| self.no_text())?;
        kept_message::read(row).map_err(|error| unreadable(self.what.clone(), error))
    }

    fn no_text(&self) -> MailStoreError {
        unreadable(self.what.clone(), NO_TEXT)
    }
}

const NO_TEXT: &str = "a column of it is no text";

fn the_message(id: Option<String>) -> String {
    id.map_or_else(
        || "a message without an ID".to_owned(),
        |id| format!("the message `{id}`"),
    )
}

/// The text in the column `index`, when it is one: a file that was damaged can have anything there.
fn text(row: &Row, index: usize) -> Result<Option<String>, MailStoreError> {
    let value = row.get_value(index).map_err(failed)?;
    Ok(value.as_text().cloned())
}

/// The first `count` columns of `row`.
fn texts(row: &Row, count: usize) -> Result<Vec<Option<String>>, MailStoreError> {
    (0..count).map(|index| text(row, index)).collect()
}

fn number(row: &Row, index: usize) -> Result<i64, MailStoreError> {
    match row.get_value(index).map_err(failed)? {
        Value::Integer(number) => Ok(number),
        _ => Err(unavailable("a column of the mail is no number")),
    }
}

async fn rows(
    connection: &Connection,
    after: &str,
    values: Vec<String>,
) -> Result<Vec<FoundRow>, MailStoreError> {
    let query = format!("SELECT {COLUMNS} FROM mail_messages WHERE {after} ORDER BY position");
    let mut rows = connection.query(&query, values).await.map_err(failed)?;
    let mut messages = Vec::new();
    while let Some(row) = rows.next().await.map_err(failed)? {
        messages.push(FoundRow::new(texts(&row, 9)?));
    }
    Ok(messages)
}

/// Where a message is, and who sent and received it.
struct Place {
    safehouse: SafehouseId,
    from: Address,
    by: Writer,
    to: Address,
    holder: Holder,
}

impl Place {
    /// The columns that say so, which a damaged text leaves alone.
    const COLUMNS: &str = "safehouse, sender, writer, recipient, holder";

    fn read(id: &MessageId, columns: Vec<Option<String>>) -> Result<Self, MailStoreError> {
        let what = || the_message(Some(id.to_string()));
        let columns = columns.into_iter().collect::<Option<Vec<_>>>();
        let columns = columns.and_then(|it| <[String; 5]>::try_from(it).ok());
        let [safehouse, from, by, to, holder] =
            columns.ok_or_else(|| unreadable(what(), NO_TEXT))?;
        let address = |it: &str| it.parse().map_err(|error| unreadable(what(), error));
        Ok(Self {
            safehouse: (safehouse.parse()).map_err(|error| unreadable(what(), error))?,
            from: address(&from)?,
            by: kept_message::read_writer(&by).map_err(|error| unreadable(what(), error))?,
            to: address(&to)?,
            holder: kept_message::read_holder(&holder)
                .ok_or_else(|| unreadable(what(), "its recipient is none"))?,
        })
    }
}

async fn open_to_reply(
    connection: &Connection,
    id: &MessageId,
    reader: &Reader,
) -> Result<Option<OpenToReply>, MailStoreError> {
    let query = format!("SELECT {} FROM mail_messages WHERE id = ?1", Place::COLUMNS);
    let mut found = connection
        .query(&query, [id.to_string()])
        .await
        .map_err(failed)?;
    let Some(found) = found.next().await.map_err(failed)? else {
        return Ok(None);
    };
    let columns = texts(&found, 5)?;
    let ends = ends_of(&[columns[2].clone(), columns[4].clone()]);
    if !reader.sees_mail_of(&ends) {
        return Ok(None);
    }
    let place = Place::read(id, columns)?;
    let (messages, holders) = taking_part(connection, place.safehouse.to_string()).await?;
    Ok(Some(OpenToReply {
        id: id.clone(),
        safehouse: place.safehouse,
        from: place.from,
        by: place.by,
        to: place.to,
        holder: place.holder,
        messages,
        holders,
    }))
}

/// How many messages `safehouse` has, and who sent or received one of them, but for whoever cannot be read.
async fn taking_part(
    connection: &Connection,
    safehouse: String,
) -> Result<(usize, BTreeSet<Holder>), MailStoreError> {
    let query = "SELECT writer, holder FROM mail_messages WHERE safehouse = ?1";
    let mut all = connection.query(query, [safehouse]).await.map_err(failed)?;
    let (mut messages, mut holders) = (0, BTreeSet::new());
    while let Some(row) = all.next().await.map_err(failed)? {
        messages += 1;
        holders.extend(ends_of(&texts(&row, 2)?));
    }
    Ok((messages, holders))
}

/// Who is named in `columns`, a writer and a holder, as far as they can be read.
fn ends_of(columns: &[Option<String>]) -> Vec<Holder> {
    let ends = columns.iter().flatten();
    ends.filter_map(|it| kept_message::read_holder(it))
        .collect()
}

/// Who sent the message `id`, and what replies to it.
async fn replies_to(
    connection: &Connection,
    id: &MessageId,
) -> Result<Option<KeptReplies>, MailStoreError> {
    let columns = Place::COLUMNS;
    let sent = format!("SELECT {columns}, position FROM mail_messages WHERE id = ?1");
    let mut sent = connection
        .query(&sent, [id.to_string()])
        .await
        .map_err(failed)?;
    let Some(sent) = sent.next().await.map_err(failed)? else {
        return Ok(None);
    };
    let columns = texts(&sent, 5)?;
    let safehouse = columns[0].clone();
    let by = (columns[2].as_deref()).and_then(|it| kept_message::read_writer(it).ok());
    let mut holders = BTreeSet::from_iter(ends_of(&[columns[2].clone(), columns[4].clone()]));
    let origin = match Place::read(id, columns) {
        Ok(place) => Origin::Read { by: place.by },
        Err(error) => {
            if let Some(safehouse) = &safehouse {
                holders.extend(taking_part(connection, safehouse.clone()).await?.1);
            }
            Origin::Unreadable {
                by,
                holders,
                reason: error.to_string(),
            }
        }
    };
    let Some(safehouse) = safehouse else {
        let replies = Vec::new();
        return Ok(Some(KeptReplies { origin, replies }));
    };
    let later = "SELECT id, message, writer, holder FROM mail_messages \
                 WHERE safehouse = ?1 AND position > ?2 ORDER BY position";
    let values = [Value::Text(safehouse), Value::Integer(number(&sent, 5)?)];
    let mut later = connection.query(later, values).await.map_err(failed)?;
    let mut replies = Vec::new();
    while let Some(row) = later.next().await.map_err(failed)? {
        let document = text(&row, 1)?;
        let replied_to = document.and_then(|it| kept_message::read_replied_to(&it).ok());
        if replied_to
            .as_ref()
            .is_some_and(|it| it.as_ref() != Some(id))
        {
            continue;
        }
        let reply = text(&row, 0)?;
        let read = reply.as_deref().unwrap_or_default().parse();
        let reply = read.map_err(|error| unreadable(the_message(reply), error))?;
        let by = text(&row, 2)?.and_then(|it| kept_message::read_writer(&it).ok());
        replies.push(match (replied_to, by) {
            (Some(_), Some(by)) => KeptReply::Reply { id: reply, by },
            (_, by) => KeptReply::Unreadable {
                id: reply,
                by,
                holder: text(&row, 3)?.and_then(|it| kept_message::read_holder(&it)),
            },
        });
    }
    Ok(Some(KeptReplies { origin, replies }))
}

/// The row of the columns [`COLUMNS`], when each is a text.
fn message_row(columns: Vec<Option<String>>) -> Option<MessageRow> {
    let columns: Vec<String> = columns.into_iter().collect::<Option<_>>()?;
    let [
        id,
        safehouse,
        sender,
        message,
        writer,
        recipient,
        holder,
        request,
        body,
    ] = columns.try_into().ok()?;
    Some(MessageRow {
        summary: SummaryRow {
            id,
            safehouse,
            sender,
            message,
            writer,
        },
        recipient,
        holder,
        request,
        body,
    })
}

/// The row of the columns [`SUMMARY_COLUMNS`], when each is a text.
fn summary_row(columns: Vec<Option<String>>) -> Option<SummaryRow> {
    let columns: Vec<String> = columns.into_iter().collect::<Option<_>>()?;
    let [id, safehouse, sender, message, writer] = columns.try_into().ok()?;
    Some(SummaryRow {
        id,
        safehouse,
        sender,
        message,
        writer,
    })
}

/// What a list says of the message at `position`.
async fn summary_at(
    connection: &Connection,
    position: i64,
) -> Result<Option<MessageSummary>, MailStoreError> {
    let query = format!("SELECT {SUMMARY_COLUMNS} FROM mail_messages WHERE position = ?1");
    let mut rows = connection
        .query(&query, [Value::Integer(position)])
        .await
        .map_err(failed)?;
    let Some(row) = rows.next().await.map_err(failed)? else {
        return Ok(None);
    };
    let columns = texts(&row, 5)?;
    let what = the_message(columns.first().cloned().flatten());
    let Some(row) = summary_row(columns) else {
        return Err(unreadable(what, NO_TEXT));
    };
    let summary = kept_message::read_summary(&row);
    summary.map(Some).map_err(|error| unreadable(what, error))
}

fn safehouse_from(id: &str, rows: &[FoundRow]) -> Result<Safehouse, MailStoreError> {
    let messages = rows.iter().map(FoundRow::read).collect::<Result<_, _>>()?;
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
    let Value::Integer(last) = row.get_value(1).map_err(failed)? else {
        return Err(unreadable(what(), "its last number is none"));
    };
    let last = u64::try_from(last).ok();
    let mark = text(&row, 0)?.ok_or_else(|| unreadable(what(), NO_TEXT))?;
    Ok(Some(MailBook {
        mark: MailMark::new(&mark).map_err(|error| unreadable(what(), error))?,
        last: last
            .and_then(NonZeroU64::new)
            .ok_or_else(|| unreadable(what(), "its last number is none"))?,
    }))
}

impl MailStore for SqliteMailStore {
    async fn book(&self) -> Result<Option<MailBook>, MailStoreError> {
        self.read(async |connection| book_of(connection).await)
            .await
    }

    async fn message(&self, id: &MessageId) -> Result<Option<Message>, MailStoreError> {
        let rows = self.rows("id = ?1", id.to_string()).await?;
        rows.first().map(FoundRow::read).transpose()
    }

    async fn safehouse_of(
        &self,
        id: &MessageId,
        reader: &Reader,
    ) -> Result<Option<SafehouseId>, MailStoreError> {
        let rows = self.rows("id = ?1", id.to_string()).await?;
        let Some(row) = rows.first().filter(|row| reader.sees_mail_of(&row.ends)) else {
            return Ok(None);
        };
        let safehouse = row.safehouse.as_ref().ok_or_else(|| row.no_text())?;
        let safehouse = safehouse.parse();
        safehouse
            .map(Some)
            .map_err(|error| unreadable(row.what.clone(), error))
    }

    async fn open_to_reply(
        &self,
        id: &MessageId,
        reader: &Reader,
    ) -> Result<Option<OpenToReply>, MailStoreError> {
        let (id, reader) = (id.clone(), reader.clone());
        self.read(async move |connection| open_to_reply(connection, &id, &reader).await)
            .await
    }

    async fn safehouse(
        &self,
        id: &SafehouseId,
        reader: &Reader,
    ) -> Result<Option<Safehouse>, MailStoreError> {
        let id = id.to_string();
        let rows = self.rows("safehouse = ?1", id.clone()).await?;
        if !rows.iter().any(|row| reader.sees_mail_of(&row.ends)) {
            return Ok(None);
        }
        safehouse_from(&id, &rows).map(Some)
    }

    async fn sent_with(
        &self,
        by: &Writer,
        request: &RequestId,
    ) -> Result<Option<Message>, MailStoreError> {
        let writer = kept_message::write_holder(&Holder::from(by));
        let values = vec![writer, request.to_string()];
        let sent = async move |connection: &mut Connection| {
            rows(connection, "writer = ?1 AND request = ?2", values).await
        };
        let rows = self.database.read(sent).await.map_err(unavailable)?;
        // A message that is found and cannot be read was sent. Of a file that is damaged nobody knows.
        let rows = rows.map_err(unavailable)?;
        rows.first().map(FoundRow::read).transpose()
    }

    async fn replies_to(&self, id: &MessageId) -> Result<Option<KeptReplies>, MailStoreError> {
        let id = id.clone();
        self.read(async move |connection| replies_to(connection, &id).await)
            .await
    }

    async fn mailbox(&self, holder: &Holder) -> Result<Mailbox, MailStoreError> {
        let holder = holder.clone();
        self.read(async move |connection| {
            let mut rows = connection
                .query(
                    "SELECT mailbox FROM mailboxes WHERE holder = ?1",
                    [kept_message::write_holder(&holder)],
                )
                .await
                .map_err(failed)?;
            let Some(row) = rows.next().await.map_err(failed)? else {
                return Ok(Mailbox::empty(holder));
            };
            let what = || format!("the mailbox of {holder}");
            let mailbox = text(&row, 0)?.ok_or_else(|| unreadable(what(), NO_TEXT))?;
            kept_mailbox::read(holder.clone(), &mailbox).map_err(|error| unreadable(what(), error))
        })
        .await
    }

    async fn holders_at(&self, address: &Address) -> Result<BTreeSet<Holder>, MailStoreError> {
        let address = address.to_string();
        self.read(async move |connection| {
            let mut holders = BTreeSet::new();
            for (who, called) in [("writer", "sender"), ("holder", "recipient")] {
                let query = format!("SELECT DISTINCT {who} FROM mail_messages WHERE {called} = ?1");
                let rows = connection.query(&query, [address.clone()]).await;
                let mut rows = rows.map_err(failed)?;
                while let Some(row) = rows.next().await.map_err(failed)? {
                    let who = text(&row, 0)?;
                    let Some(holder) = who.and_then(|it| kept_message::read_holder(&it)) else {
                        tracing::warn!(
                            "somebody that this build does not know had mail at an address"
                        );
                        continue;
                    };
                    holders.insert(holder);
                }
            }
            Ok(holders)
        })
        .await
    }

    async fn list(&self, filter: &ListFilter) -> Result<Vec<InList>, MailStoreError> {
        let filter = filter.clone();
        self.read(async move |connection| {
            let mut listed = Vec::new();
            for spans in safehouses_of(connection, &filter.of).await? {
                if listed.len() >= filter.most {
                    break;
                }
                let Ok(id) = spans.id.parse::<SafehouseId>() else {
                    tracing::warn!("a safehouse whose ID is none is left out of a list");
                    continue;
                };
                if !filter.among.holds(&id) {
                    continue;
                }
                listed.push(in_list(connection, id, &spans, filter.last).await?);
            }
            Ok(listed)
        })
        .await
    }

    async fn page(
        &self,
        scope: &Scope,
        since: Since,
        most: usize,
    ) -> Result<ScopePage, MailStoreError> {
        let held = Held::by(scope);
        self.read(async move |connection| {
            let newest = held.position_before(connection, 0).await?;
            // What is kept from here on is in no statement below, so all of them speak of the same messages.
            let last = newest.unwrap_or(0);
            let after = match since {
                Since::After(after) => i64::try_from(after).unwrap_or(i64::MAX),
                Since::Last(count) => held.position_before(connection, count).await?.unwrap_or(0),
            };
            let messages = held.messages(connection, after, last, most).await?;
            let following = held.count(connection, after, last).await?;
            Ok(ScopePage {
                after: position(after)?,
                left: following.saturating_sub(messages.len()),
                messages,
                newest: newest.map(position).transpose()?,
            })
        })
        .await
    }

    async fn save(&self, changes: &MailChanges) -> Result<(), MailStoreError> {
        let changes = changes.clone();
        let save = async move |connection: &mut Connection| {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .map_err(failed)?;
            let kept = keep(&transaction, &changes).await;
            let ended = match kept {
                Ok(()) => transaction.commit().await,
                Err(_) => transaction.rollback().await,
            };
            kept.and(ended.map_err(failed))
        };
        self.database.write(save).await.map_err(failed)?
    }
}

fn position(of: i64) -> Result<u64, MailStoreError> {
    u64::try_from(of).map_err(unavailable)
}

/// What selects the messages of a scope.
struct Held {
    condition: &'static str,
    values: Vec<Value>,
}

impl Held {
    fn by(scope: &Scope) -> Self {
        let (condition, values) = match scope {
            Scope::Everything => ("1 = 1", vec![]),
            Scope::Of(writer) => {
                let holder = kept_message::write_holder(&Holder::from(writer));
                ("(writer = ?1 OR holder = ?1)", vec![holder])
            }
            // No name holds a `%` or a `_`, which stand for any text here.
            Scope::In(workspace) => (
                "(sender = ?1 OR recipient = ?1 OR sender LIKE ?2 OR recipient LIKE ?2)",
                vec![workspace.to_string(), format!("%@{workspace}")],
            ),
            Scope::Called(address) => {
                ("(sender = ?1 OR recipient = ?1)", vec![address.to_string()])
            }
            Scope::Safehouse(id) => ("safehouse = ?1", vec![id.to_string()]),
        };
        Self {
            condition,
            values: values.into_iter().map(Value::Text).collect(),
        }
    }

    /// The position of the message that has `count` newer ones. None when there are not as many.
    async fn position_before(
        &self,
        connection: &Connection,
        count: usize,
    ) -> Result<Option<i64>, MailStoreError> {
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        let query = format!(
            "SELECT position FROM mail_messages WHERE {} ORDER BY position DESC LIMIT 1 OFFSET {count}",
            self.condition
        );
        let rows = connection.query(&query, self.values.clone()).await;
        let row = rows.map_err(failed)?.next().await.map_err(failed)?;
        row.map(|row| number(&row, 0)).transpose()
    }

    /// The condition of those after a position up to another one, with its values.
    fn between(&self, after: i64, last: i64) -> (String, Vec<Value>) {
        let mut values = self.values.clone();
        values.extend([after, last].map(Value::Integer));
        let (after, last) = (values.len() - 1, values.len());
        let condition = format!(
            "{} AND position > ?{after} AND position <= ?{last}",
            self.condition
        );
        (condition, values)
    }

    async fn count(
        &self,
        connection: &Connection,
        after: i64,
        last: i64,
    ) -> Result<usize, MailStoreError> {
        let (condition, values) = self.between(after, last);
        let query = format!("SELECT COUNT(*) FROM mail_messages WHERE {condition}");
        let rows = connection.query(&query, values).await;
        let row = rows.map_err(failed)?.next().await.map_err(failed)?;
        let row = row.ok_or_else(|| unavailable("a count has no row"))?;
        usize::try_from(number(&row, 0)?).map_err(unavailable)
    }

    async fn messages(
        &self,
        connection: &Connection,
        after: i64,
        last: i64,
        most: usize,
    ) -> Result<Vec<KeptAt>, MailStoreError> {
        let (condition, values) = self.between(after, last);
        let query = format!(
            "SELECT {COLUMNS}, position FROM mail_messages WHERE {condition} ORDER BY position LIMIT {most}"
        );
        let mut rows = connection.query(&query, values).await.map_err(failed)?;
        let mut messages = Vec::new();
        while let Some(row) = rows.next().await.map_err(failed)? {
            let message = FoundRow::new(texts(&row, 9)?).read();
            let message = message.inspect_err(
                |error| tracing::warn!(%error, "a message that is listened to cannot be read"),
            );
            messages.push(KeptAt {
                position: position(number(&row, 9)?)?,
                message: message.ok(),
            });
        }
        Ok(messages)
    }
}

/// The safehouse `id` as a list has it, also when it is damaged.
async fn in_list(
    connection: &Connection,
    id: SafehouseId,
    spans: &Spans,
    last: LastOf,
) -> Result<InList, MailStoreError> {
    match kept_safehouse(connection, &id, spans, last).await {
        Ok(safehouse) => Ok(InList::Safehouse(Box::new(safehouse))),
        Err(error @ MailStoreError::Unreadable { .. }) => {
            tracing::warn!(safehouse = %id, %error, "a safehouse in a list cannot be read");
            Ok(InList::Unreadable { id })
        }
        Err(error @ MailStoreError::Unavailable { .. }) => Err(error),
    }
}

/// Where the messages of a safehouse are.
struct Spans {
    id: String,
    messages: i64,
    first: i64,
    last: i64,
}

/// The safehouses with mail that is `of` somebody, the one with the newest message first.
async fn safehouses_of(connection: &Connection, of: &ListOf) -> Result<Vec<Spans>, MailStoreError> {
    let (among, values) = match of {
        ListOf::Mail(of) => holding_mail(of),
        ListOf::Scope(scope) => {
            let held = Held::by(scope);
            let among = format!(
                "SELECT safehouse FROM mail_messages WHERE {}",
                held.condition
            );
            (among, held.values)
        }
    };
    let query = format!(
        "SELECT safehouse, COUNT(*), MIN(position), MAX(position) AS newest FROM mail_messages \
         WHERE safehouse IN ({}) GROUP BY safehouse ORDER BY newest DESC",
        among
    );
    let mut rows = connection.query(&query, values).await.map_err(failed)?;
    let mut safehouses = Vec::new();
    while let Some(row) = rows.next().await.map_err(failed)? {
        let Some(id) = text(&row, 0)? else {
            tracing::warn!("a safehouse whose ID is no text is left out of a list");
            continue;
        };
        safehouses.push(Spans {
            id,
            messages: number(&row, 1)?,
            first: number(&row, 2)?,
            last: number(&row, 3)?,
        });
    }
    Ok(safehouses)
}

/// The statement that selects the safehouses with mail that is `of` somebody, with its values.
fn holding_mail(of: &MailOf) -> (String, Vec<Value>) {
    let (address, holders) = match of {
        MailOf::Holders(holders) => (None, holders.iter().collect::<Vec<_>>()),
        MailOf::Address { address, now } => (Some(address), now.iter().collect()),
    };
    let address = address
        .into_iter()
        .flat_map(|address| ["sender", "recipient"].map(|column| (column, address.to_string())));
    let holders = holders.into_iter().flat_map(|holder| {
        ["writer", "holder"].map(|column| (column, kept_message::write_holder(holder)))
    });
    let (mut among, mut values) = (Vec::new(), Vec::new());
    for (column, value) in address.chain(holders) {
        values.push(Value::Text(value));
        among.push(format!(
            "SELECT safehouse FROM mail_messages WHERE {column} = ?{}",
            values.len()
        ));
    }
    (among.join(" UNION "), values)
}

/// What a list says of a safehouse: from the columns of its messages, the documents of the first and the last one, and what
/// it says of the last one.
async fn kept_safehouse(
    connection: &Connection,
    id: &SafehouseId,
    spans: &Spans,
    wanted: LastOf,
) -> Result<KeptSafehouse, MailStoreError> {
    let at = async |position: i64| {
        let summary = summary_at(connection, position).await?;
        summary.ok_or_else(|| unavailable("a message is gone from where it was"))
    };
    let newest = match wanted {
        LastOf::LeftOut => None,
        LastOf::Beginning { characters } => {
            Some(newest_read(connection, id, spans.last, characters).await?)
        }
    };
    let (first, last_at, last) = match newest {
        None => {
            let first = at(spans.first).await?;
            let last_at = if spans.last == spans.first {
                first.sent_at
            } else {
                at(spans.last).await?.sent_at
            };
            (first, last_at, None)
        }
        Some(Some(newest)) => {
            let first = if newest.position == spans.first {
                newest.summary.clone()
            } else {
                at(spans.first).await?
            };
            let last_at = newest.summary.sent_at;
            let last = if newest.position == spans.last {
                LastMessage::Read {
                    summary: Box::new(newest.summary),
                    beginning: newest.beginning,
                }
            } else {
                LastMessage::Unreadable
            };
            (first, last_at, Some(last))
        }
        Some(None) => {
            let first = at(spans.first).await?;
            let last_at = first.sent_at;
            (first, last_at, Some(LastMessage::Unreadable))
        }
    };
    let is_named_as_damaged = last == Some(LastMessage::Unreadable);
    let mut with = BTreeSet::new();
    let mut rows = connection
        .query(
            "SELECT sender, recipient, position FROM mail_messages WHERE safehouse = ?1",
            [id.to_string()],
        )
        .await
        .map_err(failed)?;
    while let Some(row) = rows.next().await.map_err(failed)? {
        let is_last = number(&row, 2)? == spans.last;
        for column in [0, 1] {
            match address(&row, column)? {
                Ok(address) => {
                    with.insert(address);
                }
                Err(_) if is_last && is_named_as_damaged => {}
                Err(reason) => return Err(unreadable(format!("the safehouse `{id}`"), reason)),
            }
        }
    }
    let subject = first
        .subject
        .ok_or_else(|| unreadable(format!("the safehouse `{id}`"), "it has no subject"))?;
    Ok(KeptSafehouse {
        id: id.clone(),
        subject,
        opened_by: first.by,
        opened_from: first.from,
        with,
        messages: usize::try_from(spans.messages).map_err(unavailable)?,
        last_at,
        last,
    })
}

/// The address in a column, or why it is none.
fn address(row: &Row, column: usize) -> Result<Result<Address, String>, MailStoreError> {
    let address = text(row, column)?.ok_or_else(|| NO_TEXT.to_owned());
    Ok(address.and_then(|it| it.parse().map_err(|error: AddressError| error.to_string())))
}

/// A message of which a list can say something, with how it begins.
struct NewestRead {
    position: i64,
    summary: MessageSummary,
    beginning: Body,
}

/// The newest message of the safehouse `id` that can be read: the one at `last` when nothing is damaged. It reads no more
/// of a body than its beginning, which takes `characters` at most.
async fn newest_read(
    connection: &Connection,
    id: &SafehouseId,
    last: i64,
    characters: usize,
) -> Result<Option<NewestRead>, MailStoreError> {
    // Each character of a body takes one at least where it is read.
    let columns = format!("{SUMMARY_COLUMNS}, substr(body, 1, {characters}), position, recipient");
    let at_the_end = format!("SELECT {columns} FROM mail_messages WHERE position = ?1");
    let rows = connection.query(&at_the_end, [Value::Integer(last)]).await;
    let row = rows.map_err(failed)?.next().await.map_err(failed)?;
    let row = row.ok_or_else(|| unavailable("a message is gone from where it was"))?;
    match read_newest(&row, characters)? {
        Ok(newest) => return Ok(Some(newest)),
        Err(reason) => {
            tracing::warn!(safehouse = %id, reason, "the last message of a safehouse in a list cannot be read");
        }
    }
    let before = format!(
        "SELECT {columns} FROM mail_messages WHERE safehouse = ?1 AND position < ?2 ORDER BY position DESC"
    );
    let values = [Value::Text(id.to_string()), Value::Integer(last)];
    let mut rows = connection.query(&before, values).await.map_err(failed)?;
    while let Some(row) = rows.next().await.map_err(failed)? {
        if let Ok(newest) = read_newest(&row, characters)? {
            return Ok(Some(newest));
        }
    }
    Ok(None)
}

fn read_newest(row: &Row, characters: usize) -> Result<Result<NewestRead, String>, MailStoreError> {
    let position = number(row, 6)?;
    let (summary, body) = (summary_row(texts(row, 5)?), text(row, 5)?);
    let recipient = address(row, 7)?;
    let read = || {
        recipient?;
        let summary = summary.ok_or(NO_TEXT)?;
        let summary = kept_message::read_summary(&summary).map_err(|error| error.to_string())?;
        let body = Body::new(&body.ok_or(NO_TEXT)?).map_err(|error| error.to_string())?;
        Ok(NewestRead {
            position,
            summary,
            beginning: body.beginning(characters),
        })
    };
    Ok(read())
}

/// The statements of a save, in the transaction that `connection` is.
async fn keep(connection: &Connection, changes: &MailChanges) -> Result<(), MailStoreError> {
    if let Some(sent) = &changes.sent {
        keep_message(connection, sent).await?;
    }
    for mailbox in &changes.mailboxes {
        let document = kept_mailbox::write(mailbox).map_err(unavailable)?;
        connection
            .execute(
                "INSERT INTO mailboxes (holder, mailbox) VALUES (?1, ?2) \
                 ON CONFLICT(holder) DO UPDATE SET mailbox = excluded.mailbox",
                [kept_message::write_holder(mailbox.holder()), document],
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
        return Err(unavailable("the number of the message was used before"));
    }
    let position = i64::try_from(book.last.get()).map_err(unavailable)?;
    connection
        .execute(
            "INSERT INTO mail_book (id, mark, last_number) VALUES (?1, ?2, ?3) \
             ON CONFLICT(id) DO UPDATE SET mark = excluded.mark, last_number = excluded.last_number",
            (ROW, book.mark.to_string(), position),
        )
        .await
        .map_err(failed)?;
    let row = kept_message::write(message).map_err(unavailable)?;
    connection
        .execute(
            &format!(
                "INSERT INTO mail_messages (position, {COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
            ),
            (
                position,
                row.summary.id,
                row.summary.safehouse,
                row.summary.sender,
                row.summary.message,
                row.summary.writer,
                row.recipient,
                row.holder,
                row.request,
                row.body,
            ),
        )
        .await
        .map_err(failed)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use komrade_walkie_talkie::{Among, Body, Kind, MailStores, Subject, Writer};
    use komrade_walkie_talkie_conformance::StoreUnderTest;
    use tempfile::TempDir;

    use super::*;
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

    fn note(number: u64) -> MailChanges {
        let id: MessageId = format!("msg-7f3a9c-{number}").parse().unwrap();
        let message = Message {
            safehouse: SafehouseId::opened_by(&id),
            from: "claude@kp/api".parse().unwrap(),
            by: Writer::Session {
                id: "a1b2c3d4".into(),
            },
            to: "tom".parse().unwrap(),
            holder: Holder::Me,
            typed_to: Some("tom".to_owned()),
            kind: Kind::Note,
            subject: Some(Subject::new("The port").unwrap()),
            body: Body::default(),
            follows: None,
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
    async fn no_read_and_no_save_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("it opens");
        let store = archive.mail();
        let database = &store.database;
        let NewMessage { book, message } = note(1).sent.expect("a message");
        let me = Holder::Me;
        let filter = ListFilter {
            of: ListOf::Scope(Scope::Everything),
            among: Among::All,
            most: 1,
            last: LastOf::LeftOut,
        };

        while_the_disk_stands_still(database, store.save(&note(1)))
            .await
            .expect("kept");
        let kept = while_the_disk_stands_still(database, store.book()).await;
        assert_eq!(kept, Ok(Some(book)));
        let read = while_the_disk_stands_still(database, store.message(&message.id)).await;
        assert_eq!(read, Ok(Some(message.clone())));
        let of = while_the_disk_stands_still(
            database,
            store.safehouse_of(&message.id, &Reader::Everything),
        )
        .await;
        assert_eq!(of, Ok(Some(message.safehouse.clone())));
        let safehouse = while_the_disk_stands_still(
            database,
            store.safehouse(&message.safehouse, &Reader::Everything),
        )
        .await;
        assert!(safehouse.is_ok_and(|it| it.is_some()));
        let sent =
            while_the_disk_stands_still(database, store.sent_with(&message.by, &message.request))
                .await;
        assert_eq!(sent, Ok(Some(message.clone())));
        let mailbox = while_the_disk_stands_still(database, store.mailbox(&me)).await;
        assert_eq!(mailbox, Ok(Mailbox::empty(me.clone())));
        let holders = while_the_disk_stands_still(database, store.holders_at(&message.to)).await;
        assert_eq!(holders, Ok([me].into()));
        let listed = while_the_disk_stands_still(database, store.list(&filter)).await;
        assert_eq!(listed.map(|it| it.len()), Ok(1));
        let page = while_the_disk_stands_still(
            database,
            store.page(&Scope::Everything, Since::Last(1), 1),
        )
        .await;
        assert_eq!(page.map(|it| it.messages.len()), Ok(1));
    }

    #[tokio::test]
    async fn a_save_that_fails_after_its_message_was_written_leaves_nothing() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("it opens");
        let store = archive.mail();
        store.save(&note(1)).await.expect("kept");
        let book = store.book().await;
        write(store, "DROP TABLE mailboxes").await;

        let second = MailChanges {
            mailboxes: vec![Mailbox::empty(Holder::Me)],
            ..note(2)
        };
        let refused = store.save(&second).await;

        assert!(refused.is_err(), "the mailbox has no table");
        let id = "msg-7f3a9c-2".parse().unwrap();
        assert_eq!(store.message(&id).await, Ok(None));
        assert_eq!(store.book().await, book);
        store.save(&note(2)).await.expect("its number is free");
    }

    /// An archive in a temporary directory of its own.
    struct InArchive {
        archive: SqliteArchive,
        _directory: TempDir,
    }

    impl StoreUnderTest for InArchive {
        type Store = SqliteMailStore;

        async fn new() -> Self {
            let directory = tempfile::tempdir().expect("a temporary directory");
            let archive = SqliteArchive::open(directory.path().join("archive.db"))
                .await
                .expect("it opens");
            Self {
                archive,
                _directory: directory,
            }
        }

        fn store(&self) -> &SqliteMailStore {
            self.archive.mail()
        }

        async fn damage_message(&self, id: &MessageId) {
            let damage = format!("UPDATE mail_messages SET message = '{{}}' WHERE id = '{id}'");
            write(self.store(), &damage).await;
        }

        async fn damage_body(&self, id: &MessageId) {
            let damage = format!("UPDATE mail_messages SET body = x'00' WHERE id = '{id}'");
            write(self.store(), &damage).await;
        }

        async fn damage_sender(&self, id: &MessageId) {
            let damage = format!("UPDATE mail_messages SET sender = x'00' WHERE id = '{id}'");
            write(self.store(), &damage).await;
        }

        async fn damage_writer(&self, id: &MessageId) {
            let damage = format!("UPDATE mail_messages SET writer = x'00' WHERE id = '{id}'");
            write(self.store(), &damage).await;
        }

        async fn damage_mailbox(&self, holder: &Holder) {
            let holder = kept_message::write_holder(holder);
            let damage = format!("UPDATE mailboxes SET mailbox = '{{}}' WHERE holder = '{holder}'");
            write(self.store(), &damage).await;
        }
    }

    #[tokio::test]
    async fn the_mail_in_the_archive_passes_what_every_store_of_it_does() {
        komrade_walkie_talkie_conformance::check::<InArchive>().await;
    }

    #[tokio::test]
    async fn a_column_that_is_no_text_is_damage_of_its_message_alone() {
        let me = Reader::Everything;
        let stranger = Reader::These(vec![Holder::Session { id: "other".into() }]);
        let (first, second): (MessageId, MessageId) = (
            "msg-7f3a9c-1".parse().unwrap(),
            "msg-7f3a9c-2".parse().unwrap(),
        );
        for column in [
            "sender",
            "message",
            "writer",
            "recipient",
            "holder",
            "request",
            "body",
        ] {
            let directory = tempfile::tempdir().expect("a temporary directory");
            let archive = SqliteArchive::open(directory.path().join("archive.db"))
                .await
                .expect("it opens");
            let store = archive.mail();
            for number in [1, 2] {
                store.save(&note(number)).await.expect("kept");
            }
            let damage = format!("UPDATE mail_messages SET {column} = x'00' WHERE position = 1");
            write(store, &damage).await;

            let message = store.message(&first).await;
            let safehouse = SafehouseId::opened_by(&first);
            let mine = store.safehouse(&safehouse, &me).await;
            let of_a_stranger = store.safehouse(&safehouse, &stranger).await;
            let place_for_a_stranger = store.safehouse_of(&first, &stranger).await;
            let open = store.open_to_reply(&first, &me).await;
            let replies = store.replies_to(&first).await;
            let open_for_a_stranger = store.open_to_reply(&first, &stranger).await;

            let is_unreadable = |error: &MailStoreError| matches!(error, MailStoreError::Unreadable { what, .. } if what.contains("msg-7f3a9c-1"));
            assert!(message.is_err_and(|it| is_unreadable(&it)), "{column}");
            assert!(mine.is_err_and(|it| is_unreadable(&it)), "{column}");
            assert_eq!(of_a_stranger, Ok(None), "{column}");
            assert_eq!(place_for_a_stranger, Ok(None), "{column}");
            assert_eq!(open_for_a_stranger, Ok(None), "{column}");
            let is_text = ["message", "request", "body"].contains(&column);
            assert_eq!(open.is_ok(), is_text, "{column}");
            let replies = replies.expect("the store reads").expect("it is there");
            let is_read = match replies.origin {
                Origin::Read { .. } => true,
                Origin::Unreadable { .. } => false,
            };
            assert_eq!(is_read, is_text, "{column}");
            let unharmed = store.message(&second).await;
            assert_eq!(unharmed, Ok(note(2).sent.map(|it| it.message)), "{column}");
        }
    }

    #[tokio::test]
    async fn nobody_waits_for_a_reply_to_a_message_in_a_safehouse_that_is_none() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("it opens");
        let store = archive.mail();
        for (number, damage) in [(1, "'nowhere'"), (2, "x'00'")] {
            store.save(&note(number)).await.expect("kept");
            let damage =
                format!("UPDATE mail_messages SET safehouse = {damage} WHERE position = {number}");
            write(store, &damage).await;
            let sent: MessageId = format!("msg-7f3a9c-{number}").parse().unwrap();

            let open = store.open_to_reply(&sent, &Reader::Everything).await;
            let replies = store.replies_to(&sent).await;

            let is_open = open.is_ok();
            assert!(!is_open, "{damage}");
            let replies = replies.expect("the store reads").expect("it is there");
            match replies.origin {
                Origin::Unreadable { by, reason, .. } => {
                    assert!(by.is_some(), "{damage}");
                    assert!(reason.contains(&sent.to_string()), "{damage}");
                }
                Origin::Read { .. } => panic!("nobody knows where it is: {damage}"),
            }
        }
    }

    #[tokio::test]
    async fn a_last_message_with_a_damaged_column_hides_no_safehouse() {
        for column in ["sender", "recipient", "message", "writer", "body"] {
            let directory = tempfile::tempdir().expect("a temporary directory");
            let archive = SqliteArchive::open(directory.path().join("archive.db"))
                .await
                .expect("it opens");
            let store = archive.mail();
            let first = note(1);
            store.save(&first).await.expect("kept");
            let first = first.sent.expect("a message").message;
            let mut second = note(2);
            let last = &mut second.sent.as_mut().expect("a message").message;
            last.safehouse = first.safehouse.clone();
            last.sent_at += chrono::TimeDelta::hours(1);
            store.save(&second).await.expect("kept");
            let damage = format!("UPDATE mail_messages SET {column} = x'00' WHERE position = 2");
            write(store, &damage).await;

            let listed = store.list(&ListFilter {
                of: ListOf::Scope(Scope::Everything),
                among: Among::All,
                most: 10,
                last: LastOf::Beginning { characters: 200 },
            });

            let listed = listed.await.expect("the store lists");
            let [InList::Safehouse(safehouse)] = listed.as_slice() else {
                panic!("it is there: {listed:?}, {column}")
            };
            assert_eq!(safehouse.last, Some(LastMessage::Unreadable), "{column}");
            assert_eq!(safehouse.last_at, first.sent_at, "{column}");
            assert_eq!(safehouse.messages, 2, "{column}");
        }
    }

    #[tokio::test]
    async fn a_mailbox_that_is_no_text_is_no_empty_one() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("it opens");
        let store = archive.mail();
        write(
            store,
            "INSERT INTO mailboxes (holder, mailbox) VALUES ('me', x'00')",
        )
        .await;

        let mailbox = store.mailbox(&Holder::Me).await;

        assert!(matches!(mailbox, Err(MailStoreError::Unreadable { .. })));
    }
}
