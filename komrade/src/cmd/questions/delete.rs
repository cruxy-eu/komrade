//! `komrade delete-question`: takes a question out of the decision log.

use chrono::Utc;
use clap::Args;
use komrade_control_client::SendError;
use komrade_machine::prelude::*;
use komrade_questions_client::{DeleteQuestionError, OneQuestion, QuestionId, ReadQuestionError};

use super::{for_the_user_alone, log, not_known_who_asks, one_text};
use crate::error::CmdError;
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::{ControlPlane, SocketArgs};
use crate::prompt::{self, Agree};

/// Arguments for `komrade delete-question`.
#[derive(Args)]
pub struct DeleteQuestionArgs {
    /// The question, by its whole ID as `komrade questions --over -o json` prints it
    pub question: QuestionId,

    /// Skip the confirmation prompt
    #[arg(short = 'y', long)]
    pub yes: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Delete a question for good, once I agreed to that.
pub async fn delete_question(args: DeleteQuestionArgs) -> Result<(), CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    let agree: Agree<'_> = match args.yes {
        true => &|_| true,
        false => &prompt::confirm,
    };
    println!("{}", deleted(&daemon, args.question, agree).await?);
    Ok(())
}

pub(super) async fn deleted(
    daemon: &ControlPlane,
    id: QuestionId,
    agree: Agree<'_>,
) -> Result<String, CmdError> {
    match log::read_one(daemon, id.clone()).await? {
        Ok(OneQuestion::Open { .. }) => bail!(not_deleted(&DeleteQuestionError::Open { id })),
        Ok(one) => {
            let asks = format!(
                "{}\n\nA secret that was in it has to be replaced in any case, as its agent and others may have read \
                 it.\nDelete this question, with its code and its answers? It cannot be taken back.",
                one_text(&one, Utc::now())
            );
            if !agree(&asks) {
                return Ok("Aborted.".to_owned());
            }
        }
        // I may have deleted it before, and the archive still has it.
        Err(ReadQuestionError::NoSuchQuestion { .. }) => {}
        Err(error) => bail!(log::not_read(&error)),
    }
    let deleted = daemon.questions().delete_question(id.clone()).await;
    let deleted = deleted.map_err(|error| match &error {
        SendError::NotProven { reason } => not_known_who_asks(Some(reason)),
        error => daemon.unsent(error),
    })?;
    deleted.map_err(|error| not_deleted(&error))?;
    Ok(format!("{} is deleted.", id.short()))
}

fn not_deleted(error: &DeleteQuestionError) -> CmdError {
    match error {
        DeleteQuestionError::NotYours => for_the_user_alone(),
        DeleteQuestionError::Open { .. } => CmdError::failed(format!(
            "Nothing was deleted: {error}. `komrade answer` answers it."
        )),
        DeleteQuestionError::NotYetForGood { .. } => {
            CmdError::failed(format!("It is not deleted for good yet: {error}."))
        }
        DeleteQuestionError::NoSuchQuestion { .. }
        | DeleteQuestionError::NotRead { .. }
        | DeleteQuestionError::Unknown => {
            CmdError::failed(format!("Nothing was deleted: {error}."))
        }
    }
}
