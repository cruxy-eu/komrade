//! My answer as mail, for an agent whose command is gone that waited for it.

use std::sync::Arc;

use komrade_kernel::{SessionAddress, SessionId};
use komrade_questions::{Couriers, Letter, LetterId, Mailed, Reaches};
use komrade_sessions_server::SessionAddresses;
use komrade_walkie_talkie::{Body, Kind, RequestId, SendError, SendMessage, Subject};

use crate::control::Mounted;

/// The mail of this daemon.
pub(crate) struct CouriersHere {
    pub(crate) mounted: Arc<Mounted>,
}

impl Couriers for CouriersHere {
    async fn mail(&self, session: &SessionId, id: &LetterId, letter: &Letter) -> Mailed {
        let Some(mail) = self.mounted.mail.get() else {
            return Mailed::NoMailbox;
        };
        let Some(sessions) = self.mounted.served_sessions.get() else {
            return Mailed::NotSent;
        };
        let Ok(kept) = sessions.addresses().await else {
            return Mailed::NotSent;
        };
        let address = match address_now(&kept, session) {
            Ok(address) => address.to_string(),
            Err(mailed) => return mailed,
        };
        let (Ok(request), Ok(subject), Ok(body)) = (
            // The same one each time, so the mail knows a letter that it has already.
            RequestId::new(&id.to_string()),
            Subject::new(letter.subject()),
            Body::new(letter.body()),
        ) else {
            tracing::warn!(%id, "an answer does not fit into a message, and waits for its agent");
            return Mailed::NoMailbox;
        };
        let message = SendMessage {
            request,
            to: address,
            near: None,
            kind: Kind::Note,
            subject,
            body,
            within: None,
        };
        match mail.send(message).await {
            Some(Ok(sent)) => is_read(&sent.reaches),
            Some(Err(error)) => mailed(id, &error),
            None => Mailed::NotKnown,
        }
    }

    async fn reaches(&self, session: &SessionId) -> Reaches {
        let (Some(_), Some(sessions)) =
            (self.mounted.mail.get(), self.mounted.served_sessions.get())
        else {
            return Reaches::NotKnown;
        };
        let Ok(kept) = sessions.addresses().await else {
            return Reaches::NotKnown;
        };
        match address_now(&kept, session) {
            Ok(_) => Reaches::ItsMailbox,
            Err(Mailed::NoMailbox) => Reaches::NoMailbox,
            Err(Mailed::SessionEnded) => Reaches::SessionEnded,
            Err(Mailed::Sent | Mailed::NobodyReads | Mailed::NotSent | Mailed::NotKnown) => {
                Reaches::NotKnown
            }
        }
    }
}

/// The address of `session`, which may be another one than when it asked, or what comes of a letter to it without one.
fn address_now<'a>(
    kept: &'a SessionAddresses,
    session: &SessionId,
) -> Result<&'a SessionAddress, Mailed> {
    match kept.of.get(session) {
        Some(Some(address)) => Ok(address),
        Some(None) => Err(Mailed::NoMailbox),
        None if kept.not_read.contains(session) => Err(Mailed::NotSent),
        None => Err(Mailed::SessionEnded),
    }
}

/// What came of a letter that is in the mail, and that `reaches` whoever reads it.
fn is_read(reaches: &komrade_walkie_talkie::Reaches) -> Mailed {
    use komrade_walkie_talkie::Reaches;
    match reaches {
        Reaches::NoAgent(_) => Mailed::NobodyReads,
        Reaches::Me
        | Reaches::Session(_)
        | Reaches::SessionEnded(_)
        | Reaches::SessionWithoutAddress(_)
        | Reaches::NobodyYet
        | Reaches::WorkspaceEnded
        | Reaches::NotKnown => Mailed::Sent,
    }
}

fn mailed(id: &LetterId, error: &SendError) -> Mailed {
    match error {
        // Only this letter has its ID.
        SendError::RequestUsed { .. } => Mailed::Sent,
        SendError::NoAddress
        | SendError::Address { .. }
        | SendError::AddressesNotKnown { .. }
        | SendError::NoSuchMessage { .. }
        | SendError::ToYourself { .. }
        | SendError::EscalationToMe
        | SendError::NoSuchSafehouse { .. }
        | SendError::SafehouseFull { .. }
        | SendError::MailboxFull { .. }
        | SendError::TooMany { .. }
        | SendError::NotRead { .. } => {
            tracing::warn!(%id, %error, "an answer was not sent as mail, and is tried again");
            Mailed::NotSent
        }
        SendError::NotKept { .. }
        | SendError::EarlierNotRead { .. }
        | SendError::EarlierDamaged { .. } => {
            tracing::warn!(%id, %error, "whether an answer was sent as mail is not known, and it is tried again");
            Mailed::NotKnown
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_kernel::QuestionId;
    use komrade_questions::WhichAnswer;

    use super::*;

    #[test]
    fn only_a_letter_to_a_session_without_an_agent_is_read_by_nobody() {
        let address = || "claude@kp/api".parse::<SessionAddress>().unwrap();
        let read = |reaches| is_read(&reaches);
        assert_eq!(
            read(komrade_walkie_talkie::Reaches::NoAgent(address())),
            Mailed::NobodyReads
        );
        for reaches in [
            komrade_walkie_talkie::Reaches::Session(address()),
            komrade_walkie_talkie::Reaches::NotKnown,
        ] {
            assert_eq!(read(reaches), Mailed::Sent);
        }
    }

    #[test]
    fn a_refused_letter_is_with_nobody_and_one_that_failed_may_have_arrived() {
        let id = LetterId {
            question: QuestionId::new(&format!("q-{}", "a".repeat(QuestionId::LENGTH))).unwrap(),
            answer: WhichAnswer::First,
        };
        let request = RequestId::new(&id.to_string()).unwrap();

        let full = SendError::SafehouseFull { most: 9 };
        assert_eq!(mailed(&id, &full), Mailed::NotSent);
        let failed = SendError::NotKept {
            request: request.clone(),
            reason: "the disk is full".to_owned(),
        };
        assert_eq!(mailed(&id, &failed), Mailed::NotKnown);
        let used = SendError::RequestUsed { request };
        assert_eq!(mailed(&id, &used), Mailed::Sent);
    }

    #[test]
    fn only_a_session_of_which_nothing_is_kept_has_ended() {
        let session = |id: &str| SessionId::from(id);
        let address: SessionAddress = "claude@kp/api".parse().unwrap();
        let kept = SessionAddresses {
            of: [
                (session("a1b2c3d4"), Some(address.clone())),
                (session("b1b2c3d4"), None),
            ]
            .into(),
            not_read: [session("c1b2c3d4")].into(),
            ..SessionAddresses::default()
        };
        for (id, expected) in [
            ("a1b2c3d4", Ok(&address)),
            ("b1b2c3d4", Err(Mailed::NoMailbox)),
            ("c1b2c3d4", Err(Mailed::NotSent)),
            ("d1b2c3d4", Err(Mailed::SessionEnded)),
        ] {
            assert_eq!(address_now(&kept, &session(id)), expected, "{id}");
        }
    }
}
