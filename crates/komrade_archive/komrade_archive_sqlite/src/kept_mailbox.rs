//! What the database keeps of a mailbox, as a document of its own, and how it is read back.

use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie::{Entry, Handed, Holder, Mailbox, Read, RequestId, Wants};
use serde::{Deserialize, Serialize};

use crate::kept_message::{KeptMessageError, read_writer, write_writer};

/// What is kept of a holder is no mailbox that this build reads, or a mailbox could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptMailboxError {
    #[error("it is no mailbox: {reason}")]
    NotAMailbox { reason: String },
    #[error("the mailbox of {holder} cannot be written: {reason}")]
    NotWritten { holder: Holder, reason: String },
}

/// Everything of a mailbox but its holder.
#[derive(Serialize, Deserialize)]
struct KeptMailbox {
    entries: Vec<KeptEntry>,
    checks: Vec<KeptCheck>,
}

#[derive(Serialize, Deserialize)]
struct KeptEntry {
    message: MessageId,
    safehouse: SafehouseId,
    from: Address,
    /// Whoever wrote it, as a message has it in its column.
    by: String,
    position: u64,
    read: KeptRead,
    wants: KeptWants,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptRead {
    Unread,
    /// Whoever read it, as [`KeptEntry::by`].
    Read {
        by: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptWants {
    Nothing,
    ToBeKnown,
    Action,
    AnAnswer,
}

#[derive(Serialize, Deserialize)]
struct KeptCheck {
    request: String,
    messages: Vec<MessageId>,
}

/// The document of `mailbox`.
pub(crate) fn write(mailbox: &Mailbox) -> Result<String, KeptMailboxError> {
    let entries = mailbox.entries().iter().map(|entry| KeptEntry {
        message: entry.message.clone(),
        safehouse: entry.safehouse.clone(),
        from: entry.from.clone(),
        by: write_writer(&entry.by),
        position: entry.position,
        read: match &entry.read {
            Read::Unread => KeptRead::Unread,
            Read::Read { by } => KeptRead::Read {
                by: write_writer(by),
            },
        },
        wants: match entry.wants {
            Wants::Nothing => KeptWants::Nothing,
            Wants::ToBeKnown => KeptWants::ToBeKnown,
            Wants::Action => KeptWants::Action,
            Wants::AnAnswer => KeptWants::AnAnswer,
        },
    });
    let checks = mailbox.checks().map(|handed| KeptCheck {
        request: handed.request.to_string(),
        messages: handed.messages.clone(),
    });
    let document = KeptMailbox {
        entries: entries.collect(),
        checks: checks.collect(),
    };
    serde_json::to_string(&document).map_err(|error| KeptMailboxError::NotWritten {
        holder: mailbox.holder().clone(),
        reason: error.to_string(),
    })
}

/// The mailbox of `holder` that `document` is.
pub(crate) fn read(holder: Holder, document: &str) -> Result<Mailbox, KeptMailboxError> {
    let document: KeptMailbox = serde_json::from_str(document).map_err(not_a_mailbox)?;
    let entries = document.entries.into_iter().map(|entry| {
        Ok(Entry {
            message: entry.message,
            safehouse: entry.safehouse,
            from: entry.from,
            by: read_writer(&entry.by)?,
            position: entry.position,
            read: match entry.read {
                KeptRead::Unread => Read::Unread,
                KeptRead::Read { by } => Read::Read {
                    by: read_writer(&by)?,
                },
            },
            wants: match entry.wants {
                KeptWants::Nothing => Wants::Nothing,
                KeptWants::ToBeKnown => Wants::ToBeKnown,
                KeptWants::Action => Wants::Action,
                KeptWants::AnAnswer => Wants::AnAnswer,
            },
        })
    });
    let entries = entries.collect::<Result<_, KeptMessageError>>();
    let entries = entries.map_err(not_a_mailbox)?;
    let checks = document.checks.into_iter().map(|check| {
        Ok(Handed {
            request: RequestId::new(&check.request)?,
            messages: check.messages,
        })
    });
    let checks = checks.collect::<Result<_, komrade_walkie_talkie::RequestIdError>>();
    let checks = checks.map_err(not_a_mailbox)?;
    Mailbox::kept(holder, entries, checks).map_err(not_a_mailbox)
}

fn not_a_mailbox(reason: impl ToString) -> KeptMailboxError {
    KeptMailboxError::NotAMailbox {
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use komrade_walkie_talkie::Writer;

    use super::*;

    const DOCUMENT: &str = concat!(
        r#"{"entries":[{"message":"msg-7f3a9c-813","safehouse":"sh-7f3a9c-813","#,
        r#""from":"claude@kp/0.19/api","by":"session:a1b2c3d4","position":813,"#,
        r#""read":{"read":{"by":"session:0c7e55aa"}},"wants":"an-answer"},"#,
        r#"{"message":"msg-7f3a9c-815","safehouse":"sh-7f3a9c-815","#,
        r#""from":"claude@kp/0.19/api","by":"session:a1b2c3d4","position":815,"read":"unread","wants":"action"}],"#,
        r#""checks":[{"request":"r-0d4f7b12","messages":["msg-7f3a9c-813"]}]}"#
    );

    #[test]
    fn a_mailbox_is_one_document_and_does_not_say_whose() {
        let entry = |number: u64, read, wants| Entry {
            message: format!("msg-7f3a9c-{number}").parse().unwrap(),
            safehouse: format!("sh-7f3a9c-{number}").parse().unwrap(),
            from: "claude@kp/0.19/api".parse().unwrap(),
            by: Writer::Session {
                id: "a1b2c3d4".into(),
            },
            position: number,
            read,
            wants,
        };
        let entries = vec![
            entry(
                813,
                Read::Read {
                    by: Writer::Session {
                        id: "0c7e55aa".into(),
                    },
                },
                Wants::AnAnswer,
            ),
            entry(815, Read::Unread, Wants::Action),
        ];
        let checks = vec![Handed {
            request: RequestId::new("r-0d4f7b12").unwrap(),
            messages: vec![entries[0].message.clone()],
        }];
        let mailbox = Mailbox::kept(Holder::Me, entries, checks).unwrap();

        assert_eq!(write(&mailbox), Ok(DOCUMENT.to_owned()));
        assert_eq!(read(Holder::Me, DOCUMENT), Ok(mailbox));
    }

    #[test]
    fn what_only_wants_to_be_known_is_kept_until_it_was_read() {
        let document = DOCUMENT.replace(r#""action""#, r#""to-be-known""#);
        assert_ne!(document, DOCUMENT);

        let mailbox = read(Holder::Me, &document).unwrap();

        assert_eq!(mailbox.entries()[1].wants, Wants::ToBeKnown);
        assert_eq!(write(&mailbox), Ok(document));
    }

    #[test]
    fn a_document_that_is_no_mailbox_is_refused_and_never_an_empty_one() {
        for document in [
            "{}".to_owned(),
            String::new(),
            DOCUMENT.replace("an-answer", "nothing"),
            DOCUMENT.replace("an-answer", "a-reward"),
            DOCUMENT.replace(":815,", ":813,"),
            DOCUMENT.replace("r-0d4f7b12", "r"),
            DOCUMENT.replace("session:", "workspace:"),
        ] {
            assert!(read(Holder::Me, &document).is_err(), "{document}");
        }
    }
}
