//! My answer as mail, for an agent whose command is gone that waited for it.

use std::sync::Arc;

use komrade_kernel::{QuestionId, SessionAddress, SessionId};
use komrade_questions::{Couriers, Letter, Mailed};
use komrade_sessions_server::SessionAddresses;
use komrade_walkie_talkie::{Body, Kind, RequestId, SendError, SendMessage, Subject, Wakes};

use crate::control::Mounted;

/// The mail of this daemon.
pub(crate) struct CouriersHere {
    pub(crate) mounted: Arc<Mounted>,
}

impl Couriers for CouriersHere {
    async fn mail(&self, session: &SessionId, id: &QuestionId, letter: &Letter) -> Mailed {
        let Some(mail) = self.mounted.mail.get() else {
            return Mailed::NoMailbox;
        };
        let Some(sessions) = self.mounted.served_sessions.get() else {
            return Mailed::NotNow;
        };
        let Ok(kept) = sessions.addresses().await else {
            return Mailed::NotNow;
        };
        let address = match address_now(&kept, session) {
            Ok(address) => address.to_string(),
            Err(mailed) => return mailed,
        };
        let (Ok(request), Ok(subject), Ok(body)) = (
            // The same one each time, so the mail knows a letter that it has already.
            RequestId::new(id.as_str()),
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
            // The agent asked for it, and nobody else tells it that the answer is there.
            wakes: Wakes::AnIdleAgent,
            within: None,
        };
        match mail.send(message).await {
            Some(Ok(_)) => Mailed::Sent,
            Some(Err(error)) => mailed(id, &error),
            None => Mailed::NotNow,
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
        None if kept.not_read.contains(session) => Err(Mailed::NotNow),
        None => Err(Mailed::SessionEnded),
    }
}

fn mailed(id: &QuestionId, error: &SendError) -> Mailed {
    match error {
        // Only a letter to this question has its ID.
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
        | SendError::NotKept { .. }
        | SendError::EarlierNotRead { .. }
        | SendError::EarlierDamaged { .. }
        | SendError::NotRead { .. } => {
            tracing::warn!(%id, %error, "an answer was not sent as mail, and is tried again");
            Mailed::NotNow
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            ("c1b2c3d4", Err(Mailed::NotNow)),
            ("d1b2c3d4", Err(Mailed::SessionEnded)),
        ] {
            assert_eq!(address_now(&kept, &session(id)), expected, "{id}");
        }
    }
}
