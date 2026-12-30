//! What the database keeps of a mailbox, as a document of its own, and how it is read back.

use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie::{Entry, Handed, Holder, Mailbox, RequestId, Wakes};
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
    /// The messages in it that nobody read.
    unread: Vec<KeptEntry>,
    checks: Vec<KeptCheck>,
}

#[derive(Serialize, Deserialize)]
struct KeptEntry {
    message: MessageId,
    safehouse: SafehouseId,
    from: Address,
    /// Whoever wrote it, as a message has it in its column.
    by: String,
    /// Missing when it waits for the next turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wakes: Option<KeptWakes>,
    position: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptWakes {
    AnIdleAgent,
}

#[derive(Serialize, Deserialize)]
struct KeptCheck {
    request: String,
    messages: Vec<MessageId>,
}

/// The document of `mailbox`.
pub(crate) fn write(mailbox: &Mailbox) -> Result<String, KeptMailboxError> {
    let unread = mailbox.unread().iter().map(|entry| KeptEntry {
        message: entry.message.clone(),
        safehouse: entry.safehouse.clone(),
        from: entry.from.clone(),
        by: write_writer(&entry.by),
        wakes: match entry.wakes {
            Wakes::AnIdleAgent => Some(KeptWakes::AnIdleAgent),
            Wakes::Nobody => None,
        },
        position: entry.position,
    });
    let checks = mailbox.checks().map(|handed| KeptCheck {
        request: handed.request.to_string(),
        messages: handed.messages.clone(),
    });
    let document = KeptMailbox {
        unread: unread.collect(),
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
    let entries = document.unread.into_iter().map(|entry| {
        Ok(Entry {
            message: entry.message,
            safehouse: entry.safehouse,
            from: entry.from,
            by: read_writer(&entry.by)?,
            wakes: match entry.wakes {
                Some(KeptWakes::AnIdleAgent) => Wakes::AnIdleAgent,
                None => Wakes::Nobody,
            },
            position: entry.position,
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
    Mailbox::from_parts(holder, entries, checks).map_err(not_a_mailbox)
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
        r#"{"unread":[{"message":"msg-7f3a9c-813","safehouse":"sh-7f3a9c-813","#,
        r#""from":"claude@kp/0.19/api","by":"session:a1b2c3d4","position":813},"#,
        r#"{"message":"msg-7f3a9c-815","safehouse":"sh-7f3a9c-815","#,
        r#""from":"claude@kp/0.19/api","by":"session:a1b2c3d4","wakes":"an-idle-agent","position":815}],"#,
        r#""checks":[{"request":"r-0d4f7b12","messages":["msg-7f3a9c-809"]}]}"#
    );

    #[test]
    fn a_mailbox_is_one_document_and_does_not_say_whose() {
        let entry = |number: u64| Entry {
            message: format!("msg-7f3a9c-{number}").parse().unwrap(),
            safehouse: format!("sh-7f3a9c-{number}").parse().unwrap(),
            from: "claude@kp/0.19/api".parse().unwrap(),
            by: Writer::Session {
                id: "a1b2c3d4".into(),
            },
            wakes: Wakes::Nobody,
            position: number,
        };
        let reply = Entry {
            wakes: Wakes::AnIdleAgent,
            ..entry(815)
        };
        let entries = vec![entry(813), reply];
        let checks = vec![Handed {
            request: RequestId::new("r-0d4f7b12").unwrap(),
            messages: vec!["msg-7f3a9c-809".parse().unwrap()],
        }];
        let mailbox = Mailbox::from_parts(Holder::Me, entries, checks).unwrap();

        assert_eq!(write(&mailbox), Ok(DOCUMENT.to_owned()));
        assert_eq!(read(Holder::Me, DOCUMENT), Ok(mailbox));
    }

    #[test]
    fn a_document_that_is_no_mailbox_is_refused_and_never_an_empty_one() {
        for document in [
            "{}".to_owned(),
            String::new(),
            DOCUMENT.replace("unread", "entries"),
            DOCUMENT.replace(":815}", ":813}"),
            DOCUMENT.replace("r-0d4f7b12", "r"),
            DOCUMENT.replace("session:", "workspace:"),
        ] {
            assert!(read(Holder::Me, &document).is_err(), "{document}");
        }
    }
}
