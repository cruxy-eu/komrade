//! The mail of `komrade-dev`: a few messages between the seeded sessions and me, in its archive.

use chrono::{DateTime, Utc};
use komrade_kernel::MailMark;
use komrade_walkie_talkie::{
    Advice, Asks, Body, Choices, Entry, Holder, HoldsUp, Kind, MailBook, MailChanges, MailStore,
    MailStores, Mailbox, Message, NewMessage, Read, RequestId, Subject, Undoing, Wants, Why,
    Writer,
};
use komrade_walkie_talkie_server::WalkieTalkieContext;

use crate::archive::DevArchive;

/// The first message has the number 1.
const FIRST: std::num::NonZeroU64 = std::num::NonZeroU64::MIN;

struct Seed {
    /// The seeded session that sent it.
    session: &'static str,
    from: &'static str,
    to: &'static str,
    holder: fn() -> Holder,
    kind: fn() -> Kind,
    wants: Wants,
    subject: &'static str,
    body: &'static str,
    sent_at: &'static str,
}

const SEEDS: [Seed; 3] = [
    Seed {
        session: "c3d4e5f6",
        from: "claude@widgets/auth",
        to: "claude@widgets/main",
        holder: || Holder::Session {
            id: "b7c8d9e0".into(),
        },
        kind: || Kind::Note,
        wants: Wants::Nothing,
        subject: "The login page moved to /sign-in",
        body: "",
        sent_at: "2026-06-26T10:05:00Z",
    },
    Seed {
        session: "c3d4e5f6",
        from: "claude@widgets/auth",
        to: "dev",
        holder: || Holder::Me,
        kind: || Kind::Question {
            asks: Box::new(which_base()),
            instead_of: None,
        },
        wants: Wants::AnAnswer,
        subject: "Which base do I stack on?",
        body: "The issue names no release.\nThe last two went to release/0.19.",
        sent_at: "2026-06-26T10:12:00Z",
    },
    Seed {
        session: "b7c8d9e0",
        from: "claude@widgets/main",
        to: "dev",
        holder: || Holder::Me,
        kind: || Kind::Escalation,
        wants: Wants::Action,
        subject: "The tests need a database that is not there",
        body: "Everything else is done.",
        sent_at: "2026-06-26T10:20:00Z",
    },
];

fn which_base() -> Asks {
    let choices = [
        (
            "release/0.19",
            Some("It ships on Friday, and I port it to main after."),
        ),
        (
            "main",
            Some("0.19 ships without it, and nothing needs a port."),
        ),
    ];
    let why = Why::new("Both others went there.").ok();
    let advice = why.map(|why| Advice::Recommends { answer: 1, why });
    let holds_up = HoldsUp::new("The release of 0.19.").ok();
    let undoing = Some(Undoing::CanBeUndone);
    Asks::new(Choices::new(&choices).ok(), advice, undoing, holds_up, None).unwrap_or_default()
}

/// What the mail of `komrade-dev` is handed.
pub struct DevMail {
    archive: DevArchive,
}

impl DevMail {
    /// The mail in `archive`, which has the seeded messages from then on.
    pub async fn seeded(archive: DevArchive) -> Self {
        let mark = MailMark::new("dev000").expect("a mark");
        let mut book = MailBook { mark, last: FIRST };
        for seed in &SEEDS {
            let changes = kept(&archive, seed, book.clone()).await;
            archive
                .mail()
                .save(&changes)
                .await
                .expect("memory keeps it");
            book = book.next();
        }
        Self { archive }
    }
}

/// What keeps the message `seed` as the last one of `book`, unread.
async fn kept(archive: &DevArchive, seed: &Seed, book: MailBook) -> MailChanges {
    let id = komrade_kernel::MessageId::new(book.mark.clone(), book.last);
    let safehouse = komrade_kernel::SafehouseId::new(book.mark.clone(), book.last);
    let from: komrade_kernel::Address = seed.from.parse().expect("an address");
    let to: komrade_kernel::Address = seed.to.parse().expect("an address");
    let sent_at: DateTime<Utc> = seed.sent_at.parse().expect("a moment");
    let by = Writer::Session {
        id: seed.session.into(),
    };
    let holder = (seed.holder)();
    let mailbox = archive
        .mail()
        .mailbox(&holder)
        .await
        .expect("memory reads it");
    let mut entries = mailbox.entries().to_vec();
    entries.push(Entry {
        message: id.clone(),
        safehouse: safehouse.clone(),
        from: from.clone(),
        by: by.clone(),
        position: book.last.get(),
        read: Read::Unread,
        wants: seed.wants,
    });
    let message = Message {
        request: RequestId::new(&format!("seed-{:04}", book.last)).expect("an ID"),
        id,
        safehouse,
        from,
        by,
        to,
        holder: holder.clone(),
        typed_to: Some(seed.to.to_owned()),
        kind: (seed.kind)(),
        subject: Some(Subject::new(seed.subject).expect("a subject")),
        body: Body::new(seed.body).expect("a body"),
        in_reply_to: None,
        sent_at,
    };
    MailChanges {
        sent: Some(NewMessage { book, message }),
        mailboxes: vec![Mailbox::kept(holder, entries, Vec::new()).expect("a mailbox")],
    }
}

impl WalkieTalkieContext for DevMail {
    type Stores = DevArchive;

    fn stores(&self) -> &DevArchive {
        &self.archive
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet;

    #[tokio::test]
    async fn two_messages_wait_for_me_and_one_for_a_session() {
        let mail = DevMail::seeded(DevArchive::with(fleet::directory(), [])).await;
        let waiting = async |holder: Holder| {
            let mailbox = mail.archive.mail().mailbox(&holder).await.unwrap();
            let unread = mailbox.unread().count();
            (
                unread,
                mailbox.entries().iter().filter(|it| it.waits()).count(),
            )
        };

        assert_eq!(waiting(Holder::Me).await, (2, 2));
        assert_eq!(waiting((SEEDS[0].holder)()).await, (1, 0));
    }
}
