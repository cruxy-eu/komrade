//! What the database keeps of a message, as a document of its own, and how it is read back.
//!
//! What a message is looked up by stands in columns next to the document, and nowhere in it.
//! No error here says anything of what was written.

use std::fmt;

use chrono::{DateTime, SecondsFormat, Utc};
use komrade_kernel::{Address, MessageId, SafehouseId, WorkspaceAddress};
use komrade_walkie_talkie::{
    Body, Comes, Holder, Kind, Message, MessageSummary, Options, RequestId, Subject, Writer,
};
use serde::{Deserialize, Serialize};

/// What is kept is no message that this build reads, or a message could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptMessageError {
    #[error("it is no message: {reason}")]
    NotAMessage { reason: String },
    #[error("the message `{id}` cannot be written: {reason}")]
    NotWritten { id: MessageId, reason: String },
}

/// The columns of a message, but its position.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct MessageRow {
    pub(crate) summary: SummaryRow,
    pub(crate) recipient: String,
    /// Whose mailbox it went to, as `writer` has it.
    pub(crate) holder: String,
    pub(crate) request: String,
    pub(crate) body: String,
}

/// The columns that a list needs.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SummaryRow {
    pub(crate) id: String,
    pub(crate) safehouse: String,
    pub(crate) sender: String,
    /// The document.
    pub(crate) message: String,
    /// `me`, or `session:` and its ID.
    pub(crate) writer: String,
}

impl fmt::Debug for MessageRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MessageRow({})", self.summary.id)
    }
}

impl fmt::Debug for SummaryRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SummaryRow({})", self.id)
    }
}

#[derive(Serialize, Deserialize)]
struct KeptMessage {
    kind: KeptKind,
    /// The answers that a question gives to choose from, when it gives any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    typed_to: Option<String>,
    in_reply_to: Option<MessageId>,
    sent_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptKind {
    Note,
    Question,
    /// The first one, which closes its question.
    Answer,
    LaterAnswer,
    Escalation,
}

/// What a column has of `holder`.
pub(crate) fn write_holder(holder: &Holder) -> String {
    match holder {
        Holder::Me => ME.to_owned(),
        Holder::Session { id } => format!("{SESSION}{id}"),
        Holder::Workspace { address, placed_at } => match placed_at {
            Some(placed_at) => {
                let placed_at = placed_at.to_rfc3339_opts(SecondsFormat::AutoSi, true);
                format!("{WORKSPACE}{address}{PLACED_AT}{placed_at}")
            }
            None => format!("{WORKSPACE}{address}"),
        },
    }
}

const ME: &str = "me";
const SESSION: &str = "session:";
const WORKSPACE: &str = "workspace:";
/// No address of a workspace has it.
const PLACED_AT: char = '@';

/// Whom a column names, when this build knows them.
pub(crate) fn read_holder(column: &str) -> Option<Holder> {
    if column == ME {
        return Some(Holder::Me);
    }
    if let Some(workspace) = column.strip_prefix(WORKSPACE) {
        let (address, placed_at) = match workspace.split_once(PLACED_AT) {
            Some((address, placed_at)) => (address, Some(placed_at)),
            None => (workspace, None),
        };
        let placed_at = placed_at.map(DateTime::parse_from_rfc3339).transpose();
        return Some(Holder::Workspace {
            address: address.parse::<WorkspaceAddress>().ok()?,
            placed_at: placed_at.ok()?.map(|it| it.to_utc()),
        });
    }
    let id = column.strip_prefix(SESSION).filter(|id| !id.is_empty())?;
    Some(Holder::Session { id: id.into() })
}

/// The same of whoever wrote a message.
pub(crate) fn write_writer(writer: &Writer) -> String {
    write_holder(&Holder::from(writer))
}

pub(crate) fn read_writer(column: &str) -> Result<Writer, KeptMessageError> {
    match read_holder(column) {
        Some(Holder::Me) => Ok(Writer::Me),
        Some(Holder::Session { id }) => Ok(Writer::Session { id }),
        Some(Holder::Workspace { .. }) | None => {
            Err(not_a_message("nobody that this build knows wrote it"))
        }
    }
}

/// The row of `message`.
pub(crate) fn write(message: &Message) -> Result<MessageRow, KeptMessageError> {
    let (kind, options) = match &message.kind {
        Kind::Note => (KeptKind::Note, None),
        Kind::Question { options } => (KeptKind::Question, options.as_ref()),
        Kind::Answer {
            comes: Comes::First,
        } => (KeptKind::Answer, None),
        Kind::Answer {
            comes: Comes::Later,
        } => (KeptKind::LaterAnswer, None),
        Kind::Escalation => (KeptKind::Escalation, None),
    };
    let document = KeptMessage {
        kind,
        options: options.map(|options| options.iter().map(str::to_owned).collect()),
        subject: (message.subject.as_ref()).map(|it| it.as_str().to_owned()),
        typed_to: message.typed_to.clone(),
        in_reply_to: message.in_reply_to.clone(),
        sent_at: message.sent_at,
    };
    let document = serde_json::to_string(&document);
    Ok(MessageRow {
        summary: SummaryRow {
            id: message.id.to_string(),
            safehouse: message.safehouse.to_string(),
            sender: message.from.to_string(),
            writer: write_writer(&message.by),
            message: document.map_err(|error| KeptMessageError::NotWritten {
                id: message.id.clone(),
                reason: place_of(&error),
            })?,
        },
        recipient: message.to.to_string(),
        holder: write_holder(&message.holder),
        request: message.request.to_string(),
        body: message.body.as_str().to_owned(),
    })
}

/// The message that `row` is.
pub(crate) fn read(row: &MessageRow) -> Result<Message, KeptMessageError> {
    let document = parsed(&row.summary)?;
    let (typed_to, in_reply_to) = (document.typed_to.clone(), document.in_reply_to.clone());
    let summary = summary_of(&row.summary, document)?;
    Ok(Message {
        id: summary.id,
        safehouse: summary.safehouse,
        from: summary.from,
        by: summary.by,
        to: row.recipient.parse::<Address>().map_err(not_a_message)?,
        holder: read_holder(&row.holder)
            .ok_or_else(|| not_a_message("nobody that this build knows holds it"))?,
        typed_to,
        kind: summary.kind,
        subject: summary.subject,
        body: Body::new(&row.body).map_err(not_a_message)?,
        in_reply_to,
        request: RequestId::new(&row.request).map_err(not_a_message)?,
        sent_at: summary.sent_at,
    })
}

/// What a list says of the message that `row` is.
pub(crate) fn read_summary(row: &SummaryRow) -> Result<MessageSummary, KeptMessageError> {
    summary_of(row, parsed(row)?)
}

fn parsed(row: &SummaryRow) -> Result<KeptMessage, KeptMessageError> {
    serde_json::from_str(&row.message).map_err(|error| not_a_message(place_of(&error)))
}

fn summary_of(row: &SummaryRow, document: KeptMessage) -> Result<MessageSummary, KeptMessageError> {
    let is_answer = matches!(document.kind, KeptKind::Answer | KeptKind::LaterAnswer);
    if is_answer && document.subject.is_some() {
        return Err(not_a_message("it is an answer, and has a subject"));
    }
    let options = document.options.map(|options| Options::new(&options));
    let options = options.transpose().map_err(not_a_message)?;
    Ok(MessageSummary {
        id: row.id.parse().map_err(not_a_message)?,
        safehouse: row
            .safehouse
            .parse::<SafehouseId>()
            .map_err(not_a_message)?,
        from: row.sender.parse::<Address>().map_err(not_a_message)?,
        by: read_writer(&row.writer)?,
        kind: match document.kind {
            KeptKind::Note => Kind::Note,
            KeptKind::Question => Kind::Question { options },
            KeptKind::Answer => Kind::Answer {
                comes: Comes::First,
            },
            KeptKind::LaterAnswer => Kind::Answer {
                comes: Comes::Later,
            },
            KeptKind::Escalation => Kind::Escalation,
        },
        subject: match document.subject {
            Some(subject) => Some(Subject::new(&subject).map_err(not_a_message)?),
            None => None,
        },
        sent_at: document.sent_at,
    })
}

fn not_a_message(reason: impl ToString) -> KeptMessageError {
    KeptMessageError::NotAMessage {
        reason: reason.to_string(),
    }
}

/// Where a document is wrong. What the parser says of it can repeat a text of the message.
fn place_of(error: &serde_json::Error) -> String {
    let what = match error.classify() {
        serde_json::error::Category::Io => "not written",
        serde_json::error::Category::Syntax => "no JSON",
        serde_json::error::Category::Data => "a value of another kind",
        serde_json::error::Category::Eof => "cut off",
    };
    format!("{what} at line {} column {}", error.line(), error.column())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Message {
        Message {
            id: "msg-7f3a9c-815".parse().unwrap(),
            safehouse: "sh-7f3a9c-813".parse().unwrap(),
            from: "claude@kp/0.19/api".parse().unwrap(),
            by: Writer::Session {
                id: "a1b2c3d4".into(),
            },
            to: "tom".parse().unwrap(),
            holder: Holder::Me,
            typed_to: Some("tom".to_owned()),
            kind: Kind::Question {
                options: Some(Options::new(&["release/0.19", "main"]).unwrap()),
            },
            subject: Some(Subject::new("Which base?").unwrap()),
            body: Body::new("Release\nor main?").unwrap(),
            in_reply_to: Some("msg-7f3a9c-813".parse().unwrap()),
            request: RequestId::new("r-8f2k1q9z").unwrap(),
            sent_at: DateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn a_message_is_its_columns_and_a_document_of_the_rest() {
        let row = write(&question()).unwrap();

        assert_eq!(
            row,
            MessageRow {
                summary: SummaryRow {
                    id: "msg-7f3a9c-815".to_owned(),
                    safehouse: "sh-7f3a9c-813".to_owned(),
                    sender: "claude@kp/0.19/api".to_owned(),
                    writer: "session:a1b2c3d4".to_owned(),
                    message: concat!(
                        r#"{"kind":"question","options":["release/0.19","main"],"#,
                        r#""subject":"Which base?","typed_to":"tom","#,
                        r#""in_reply_to":"msg-7f3a9c-813","sent_at":"1970-01-01T00:00:00Z"}"#
                    )
                    .to_owned(),
                },
                recipient: "tom".to_owned(),
                holder: "me".to_owned(),
                request: "r-8f2k1q9z".to_owned(),
                body: "Release\nor main?".to_owned(),
            }
        );
        assert_eq!(read(&row), Ok(question()));
        let summary = MessageSummary::from(&question());
        assert_eq!(read_summary(&row.summary), Ok(summary));
    }

    #[test]
    fn a_workspace_that_holds_a_message_is_kept_with_when_it_was_placed() {
        let placed_at = DateTime::from_timestamp(1_798_000_000, 120_000_000).unwrap();
        for (placed_at, column) in [
            (
                Some(placed_at),
                "workspace:kp/0.19/main@2026-12-23T04:26:40.120Z",
            ),
            (None, "workspace:kp/0.19/main"),
        ] {
            let address = "kp/0.19/main".parse().unwrap();
            let message = Message {
                to: "kp/0.19/main".parse().unwrap(),
                holder: Holder::Workspace { address, placed_at },
                ..question()
            };
            let row = write(&message).unwrap();

            assert_eq!(row.holder, column);
            assert_eq!(read(&row), Ok(message));
        }
    }

    #[test]
    fn a_note_of_mine_names_no_options() {
        let note = Message {
            by: Writer::Me,
            kind: Kind::Note,
            body: Body::default(),
            in_reply_to: None,
            ..question()
        };
        let row = write(&note).unwrap();

        assert_eq!(
            row.summary.message,
            r#"{"kind":"note","subject":"Which base?","typed_to":"tom","in_reply_to":null,"sent_at":"1970-01-01T00:00:00Z"}"#
        );
        assert_eq!(row.summary.writer, "me");
        assert_eq!(read(&row), Ok(note));
    }

    #[test]
    fn a_reply_is_kept_without_a_subject() {
        let reply = Message {
            kind: Kind::Answer {
                comes: Comes::First,
            },
            subject: None,
            typed_to: None,
            ..question()
        };
        let row = write(&reply).unwrap();

        assert_eq!(
            row.summary.message,
            r#"{"kind":"answer","in_reply_to":"msg-7f3a9c-813","sent_at":"1970-01-01T00:00:00Z"}"#
        );
        assert_eq!(read(&row), Ok(reply));
    }

    #[test]
    fn an_answer_with_a_subject_is_refused_also_by_itself() {
        for comes in [Comes::First, Comes::Later] {
            let answer = Message {
                kind: Kind::Answer { comes },
                ..question()
            };
            let row = write(&answer).unwrap();

            let error = not_a_message("it is an answer, and has a subject");
            assert_eq!(read(&row), Err(error.clone()));
            assert_eq!(read_summary(&row.summary), Err(error));
        }
    }

    #[test]
    fn a_document_that_is_no_message_is_refused_and_nothing_of_it_is_said() {
        let row = write(&question()).unwrap();
        let documents = [
            r#""secret""#.to_owned(),
            r#"{"kind":"secret""#.to_owned(),
            row.summary.message.replace("question", "secret"),
            row.summary.message.replace("813", "secret"),
            (row.summary.message).replace("\"Which base?\"", "[\"secret\"]"),
            row.summary.message.replace("Which base?", ""),
        ];

        for message in documents {
            let row = MessageRow {
                summary: SummaryRow {
                    message,
                    ..row.summary.clone()
                },
                request: "secret".to_owned(),
                ..row.clone()
            };
            let refused = read(&row).expect_err("it is no message");
            assert!(!refused.to_string().contains("secret"), "{refused}");
        }
        for writer in [
            "secret",
            "session:",
            "workspace:secret",
            "workspace:kp/a@secret",
        ] {
            let written_by = |writer: &str| SummaryRow {
                writer: writer.to_owned(),
                ..row.summary.clone()
            };
            let row = MessageRow {
                summary: written_by(writer),
                ..row.clone()
            };
            let refused = read(&row).expect_err("nobody wrote it");
            assert!(!refused.to_string().contains("secret"), "{refused}");
            let row = MessageRow {
                summary: written_by("me"),
                holder: writer.to_owned(),
                ..row
            };
            let refused = read(&row).expect_err("nobody holds it");
            assert!(!refused.to_string().contains("secret"), "{refused}");
        }
    }

    #[test]
    fn no_debug_says_what_was_written() {
        let row = write(&question()).unwrap();

        let said = format!("{row:?} {:?}", row.summary);

        assert_eq!(
            said,
            "MessageRow(msg-7f3a9c-815) SummaryRow(msg-7f3a9c-815)"
        );
    }
}
