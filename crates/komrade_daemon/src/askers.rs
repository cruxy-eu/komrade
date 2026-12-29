//! Whether those who asked me something still do, and who stands still in a terminal: what the sessions know, as the
//! questions ask for it.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use komrade_kernel::SessionAddress;
use komrade_questions::{
    Asker, Askers, AskersError, InTerminal, QuestionRef, SeenInTerminals, StandsStillOn, StillAsks,
};
use komrade_sessions_api::BlockedOn;
use komrade_sessions_server::{AskedAt, WaitsForMe, WaitsSince};
use komrade_walkie_talkie::NotWoken;

use crate::control::Mounted;
use crate::question_refs;

/// Those who ask on this daemon.
pub(crate) struct AskersHere {
    pub(crate) mounted: Arc<Mounted>,
}

impl Askers for AskersHere {
    async fn still_asks(&self, asker: &Asker) -> StillAsks {
        let Some(sessions) = self.mounted.served_sessions.get() else {
            return StillAsks::NotKnown;
        };
        let asked = AskedAt {
            session: asker.session.clone(),
            run: asker.start.as_str().to_owned(),
            process: asker.process,
            helper: asker.helper.clone(),
            order: asker.order,
        };
        match sessions.waits_since(asked).await {
            WaitsSince::Waits => StillAsks::Asks,
            WaitsSince::WentOn => StillAsks::WentOn,
            WaitsSince::Interrupted => StillAsks::Interrupted,
            WaitsSince::Gone => StillAsks::Gone,
            WaitsSince::NotKnown => StillAsks::NotKnown,
        }
    }

    async fn refs(&self, address: Option<&SessionAddress>) -> Vec<QuestionRef> {
        match address {
            Some(address) => question_refs::of(address, &self.mounted).await,
            None => Vec::new(),
        }
    }

    async fn in_terminals(&self) -> Result<SeenInTerminals, AskersError> {
        let sessions = self.mounted.served_sessions.get();
        let sessions = sessions.ok_or_else(|| AskersError {
            reason: "the feature `sessions` of this daemon does not run".to_owned(),
        })?;
        let waiting = sessions.waiting().await.map_err(|error| AskersError {
            reason: error.to_string(),
        })?;
        let mut seen = SeenInTerminals {
            all: waiting.all.into_iter().map(in_terminal).collect(),
            not_read: waiting.not_read,
        };
        // Without the mail nobody was to be woken.
        if let Some(mail) = self.mounted.mail.get()
            && let Some(not_woken) = mail.not_woken().await
        {
            let has_any = !not_woken.all.is_empty() || !not_woken.not_known.is_empty();
            (self.mounted.names_not_woken).store(has_any, Ordering::Relaxed);
            let all = not_woken.all.into_iter().map(could_not_be_woken);
            seen.all.extend(all);
            seen.not_read.extend(not_woken.not_known);
        }
        Ok(seen)
    }
}

fn could_not_be_woken(agent: NotWoken) -> InTerminal {
    InTerminal {
        session: agent.session,
        address: Some(agent.address),
        helper: None,
        on: StandsStillOn::Mail,
        since: agent.since,
    }
}

fn in_terminal(waits: WaitsForMe) -> InTerminal {
    InTerminal {
        session: waits.session,
        address: waits.address,
        helper: waits.helper,
        on: match waits.on {
            Some(BlockedOn::Question) => StandsStillOn::Question,
            Some(BlockedOn::Permission) => StandsStillOn::Permission,
            Some(BlockedOn::Auth) => StandsStillOn::Login,
            None => StandsStillOn::NotSaid,
        },
        since: waits.since,
    }
}
