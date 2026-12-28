//! What the database keeps of a mailbox, as a document of its own, and how it is read back.

use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie::{Entry, Handed, Mailbox, Read, RequestId, Wants};
use serde::{Deserialize, Serialize};

/// What is kept under an address is no mailbox that this build reads, or a mailbox could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptMailboxError {
    #[error("it is no mailbox: {reason}")]
    NotAMailbox { reason: String },
    #[error("the mailbox of `{address}` cannot be written: {reason}")]
    NotWritten { address: Address, reason: String },
}

/// Everything of a mailbox but the address that names it.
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
    position: u64,
    read: KeptRead,
    wants: KeptWants,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptRead {
    Unread,
    Read,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptWants {
    Nothing,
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
        position: entry.position,
        read: match entry.read {
            Read::Unread => KeptRead::Unread,
            Read::Read => KeptRead::Read,
        },
        wants: match entry.wants {
            Wants::Nothing => KeptWants::Nothing,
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
        address: mailbox.address().clone(),
        reason: error.to_string(),
    })
}

/// The mailbox of `address` that `document` is.
pub(crate) fn read(address: Address, document: &str) -> Result<Mailbox, KeptMailboxError> {
    let document: KeptMailbox = serde_json::from_str(document).map_err(not_a_mailbox)?;
    let entries = document.entries.into_iter().map(|entry| Entry {
        message: entry.message,
        safehouse: entry.safehouse,
        from: entry.from,
        position: entry.position,
        read: match entry.read {
            KeptRead::Unread => Read::Unread,
            KeptRead::Read => Read::Read,
        },
        wants: match entry.wants {
            KeptWants::Nothing => Wants::Nothing,
            KeptWants::Action => Wants::Action,
            KeptWants::AnAnswer => Wants::AnAnswer,
        },
    });
    let checks = document.checks.into_iter().map(|check| {
        Ok(Handed {
            request: RequestId::new(&check.request)?,
            messages: check.messages,
        })
    });
    let checks = checks.collect::<Result<_, komrade_walkie_talkie::RequestIdError>>();
    let checks = checks.map_err(not_a_mailbox)?;
    Mailbox::kept(address, entries.collect(), checks).map_err(not_a_mailbox)
}

fn not_a_mailbox(reason: impl ToString) -> KeptMailboxError {
    KeptMailboxError::NotAMailbox {
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCUMENT: &str = concat!(
        r#"{"entries":[{"message":"msg-7f3a9c-813","safehouse":"sh-7f3a9c-813","#,
        r#""from":"claude@kp/0.19/api","position":813,"read":"read","wants":"an-answer"},"#,
        r#"{"message":"msg-7f3a9c-815","safehouse":"sh-7f3a9c-815","#,
        r#""from":"claude@kp/0.19/api","position":815,"read":"unread","wants":"action"}],"#,
        r#""checks":[{"request":"r-0d4f7b12","messages":["msg-7f3a9c-813"]}]}"#
    );

    fn me() -> Address {
        "tom".parse().unwrap()
    }

    #[test]
    fn a_mailbox_is_one_document_under_its_address() {
        let entry = |number: u64, read, wants| Entry {
            message: format!("msg-7f3a9c-{number}").parse().unwrap(),
            safehouse: format!("sh-7f3a9c-{number}").parse().unwrap(),
            from: "claude@kp/0.19/api".parse().unwrap(),
            position: number,
            read,
            wants,
        };
        let entries = vec![
            entry(813, Read::Read, Wants::AnAnswer),
            entry(815, Read::Unread, Wants::Action),
        ];
        let checks = vec![Handed {
            request: RequestId::new("r-0d4f7b12").unwrap(),
            messages: vec![entries[0].message.clone()],
        }];
        let mailbox = Mailbox::kept(me(), entries, checks).unwrap();

        assert_eq!(write(&mailbox), Ok(DOCUMENT.to_owned()));
        assert_eq!(read(me(), DOCUMENT), Ok(mailbox));
    }

    #[test]
    fn a_document_that_is_no_mailbox_is_refused_and_never_an_empty_one() {
        for document in [
            "{}".to_owned(),
            String::new(),
            DOCUMENT.replace("an-answer", "nothing"),
            DOCUMENT.replace("an-answer", "a-reward"),
            DOCUMENT.replace(":815", ":813"),
            DOCUMENT.replace("r-0d4f7b12", "r"),
        ] {
            assert!(read(me(), &document).is_err(), "{document}");
        }
    }
}
