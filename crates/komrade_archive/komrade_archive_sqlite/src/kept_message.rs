//! What the database keeps of a message, as a document of its own, and how it is read back.
//!
//! What a message is looked up by stands in columns next to the document, and nowhere in it.
//! No error here says anything of what was written.

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie::{Body, Kind, Message, Options, RequestId, Subject, Writer};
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MessageRow {
    pub(crate) id: String,
    pub(crate) safehouse: String,
    pub(crate) sender: String,
    pub(crate) recipient: String,
    pub(crate) request: String,
    pub(crate) message: String,
}

#[derive(Serialize, Deserialize)]
struct KeptMessage {
    by: KeptWriter,
    kind: KeptKind,
    /// The answers that a question gives to choose from, when it gives any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<Vec<String>>,
    subject: String,
    body: String,
    in_reply_to: Option<MessageId>,
    sent_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptWriter {
    Me,
    Session,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptKind {
    Note,
    Question,
    Answer,
    Escalation,
}

/// The row of `message`.
pub(crate) fn write(message: &Message) -> Result<MessageRow, KeptMessageError> {
    let (kind, options) = match &message.kind {
        Kind::Note => (KeptKind::Note, None),
        Kind::Question { options } => (KeptKind::Question, options.as_ref()),
        Kind::Answer => (KeptKind::Answer, None),
        Kind::Escalation => (KeptKind::Escalation, None),
    };
    let document = KeptMessage {
        by: match message.by {
            Writer::Me => KeptWriter::Me,
            Writer::Session => KeptWriter::Session,
        },
        kind,
        options: options.map(|options| options.iter().map(str::to_owned).collect()),
        subject: message.subject.as_str().to_owned(),
        body: message.body.as_str().to_owned(),
        in_reply_to: message.in_reply_to.clone(),
        sent_at: message.sent_at,
    };
    let document = serde_json::to_string(&document);
    Ok(MessageRow {
        id: message.id.to_string(),
        safehouse: message.safehouse.to_string(),
        sender: message.from.to_string(),
        recipient: message.to.to_string(),
        request: message.request.to_string(),
        message: document.map_err(|error| KeptMessageError::NotWritten {
            id: message.id.clone(),
            reason: place_of(&error),
        })?,
    })
}

/// The message that `row` is.
pub(crate) fn read(row: &MessageRow) -> Result<Message, KeptMessageError> {
    let document: KeptMessage =
        serde_json::from_str(&row.message).map_err(|error| not_a_message(place_of(&error)))?;
    let options = document.options.map(|options| Options::new(&options));
    let options = options.transpose().map_err(not_a_message)?;
    Ok(Message {
        id: row.id.parse().map_err(not_a_message)?,
        safehouse: row
            .safehouse
            .parse::<SafehouseId>()
            .map_err(not_a_message)?,
        from: row.sender.parse::<Address>().map_err(not_a_message)?,
        by: match document.by {
            KeptWriter::Me => Writer::Me,
            KeptWriter::Session => Writer::Session,
        },
        to: row.recipient.parse::<Address>().map_err(not_a_message)?,
        kind: match document.kind {
            KeptKind::Note => Kind::Note,
            KeptKind::Question => Kind::Question { options },
            KeptKind::Answer => Kind::Answer,
            KeptKind::Escalation => Kind::Escalation,
        },
        subject: Subject::new(&document.subject).map_err(not_a_message)?,
        body: Body::new(&document.body).map_err(not_a_message)?,
        in_reply_to: document.in_reply_to,
        request: RequestId::new(&row.request).map_err(not_a_message)?,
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
            by: Writer::Session,
            to: "tom".parse().unwrap(),
            kind: Kind::Question {
                options: Some(Options::new(&["release/0.19", "main"]).unwrap()),
            },
            subject: Subject::new("Which base?").unwrap(),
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
                id: "msg-7f3a9c-815".to_owned(),
                safehouse: "sh-7f3a9c-813".to_owned(),
                sender: "claude@kp/0.19/api".to_owned(),
                recipient: "tom".to_owned(),
                request: "r-8f2k1q9z".to_owned(),
                message: concat!(
                    r#"{"by":"session","kind":"question","options":["release/0.19","main"],"#,
                    r#""subject":"Which base?","body":"Release\nor main?","#,
                    r#""in_reply_to":"msg-7f3a9c-813","sent_at":"1970-01-01T00:00:00Z"}"#
                )
                .to_owned(),
            }
        );
        assert_eq!(read(&row), Ok(question()));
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
            row.message,
            r#"{"by":"me","kind":"note","subject":"Which base?","body":"","in_reply_to":null,"sent_at":"1970-01-01T00:00:00Z"}"#
        );
        assert_eq!(read(&row), Ok(note));
    }

    #[test]
    fn a_document_that_is_no_message_is_refused_and_nothing_of_it_is_said() {
        let row = write(&question()).unwrap();
        let documents = [
            r#""secret""#.to_owned(),
            r#"{"by":"secret""#.to_owned(),
            row.message.replace("question", "secret"),
            row.message.replace("815", "secret"),
            row.message.replace("\"Which base?\"", "[\"secret\"]"),
            row.message.replace("Which base?", ""),
        ];

        for message in documents {
            let row = MessageRow {
                request: "secret".to_owned(),
                message,
                ..row.clone()
            };
            let refused = read(&row).expect_err("it is no message");
            assert!(!refused.to_string().contains("secret"), "{refused}");
        }
    }
}
