//! Which conversation the agent of a session was in last, kept with the session.

use komrade_session::{Answer, Conversation, Request, SessionId};

use crate::client::Context;
use crate::client::run::{NotAnswered, Run};

#[derive(thiserror::Error, Debug)]
pub enum KeepConversationError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the conversation was not kept: {error}")]
    Refused {
        error: komrade_session::KeepConversationError,
    },
    #[error("the conversation was not kept: {reason}")]
    NotAnswered { reason: String },
}

pub(in crate::client) async fn keep<C: Context>(
    ctx: &C,
    id: SessionId,
    conversation: Conversation,
) -> Result<(), KeepConversationError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| KeepConversationError::NotLoaded {
            reason: error.reason,
        })?;
    match run
        .ask(Request::KeepConversation { id, conversation })
        .await
    {
        Ok(Answer::ConversationKept(result)) => {
            result.map_err(|error| KeepConversationError::Refused { error })
        }
        Ok(answer) => Err(KeepConversationError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(KeepConversationError::NotAnswered {
            reason: error.reason,
        }),
    }
}
