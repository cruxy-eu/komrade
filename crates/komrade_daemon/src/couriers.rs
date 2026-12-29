//! My answer as mail, for an agent whose command is gone that waited for it.

use std::sync::Arc;

use komrade_kernel::{QuestionId, SessionId};
use komrade_questions::{Couriers, Letter, Mailed};
use komrade_walkie_talkie::{Body, RequestId, Says, SendError, SendMessage, Subject};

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
        // It may have another address than when it asked.
        let address = match kept.of.get(session) {
            Some(Some(address)) => address.to_string(),
            Some(None) => return Mailed::NoMailbox,
            None => return Mailed::NotNow,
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
            says: Says::Note,
            subject,
            body,
            within: None,
        };
        match mail.send(message).await {
            Some(Ok(_)) => Mailed::Sent,
            Some(Err(error)) => mailed(id, &error),
            None => Mailed::NotNow,
        }
    }
}

fn mailed(id: &QuestionId, error: &SendError) -> Mailed {
    match error {
        // Only a letter to this question has its ID.
        SendError::RequestUsed { .. } => Mailed::Sent,
        SendError::NoAddress
        | SendError::NotASession
        | SendError::Address { .. }
        | SendError::GoesBack { .. }
        | SendError::AddressesNotKnown { .. }
        | SendError::NoSuchMessage { .. }
        | SendError::NotClosed { .. }
        | SendError::AskedOfAnother { .. }
        | SendError::ToYourself { .. }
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
