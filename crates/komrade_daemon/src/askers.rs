//! Whether those who asked me something still do, and who stands still in a terminal: what the sessions know, as the
//! questions ask for it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use komrade_kernel::SessionAddress;
use komrade_questions::{
    Asker, Askers, AskersError, InTerminal, QuestionRef, SeenInTerminals, StandsStillOn, StillAsks,
    WantsToRun,
};
use komrade_sessions_api::BlockedOn;
use komrade_sessions_server::{AskedAt, RestingAgent, WaitsForMe, WaitsSince};
use komrade_walkie_talkie::{AgentProcess, Resting};
use komrade_walkie_talkie_server::NotWoken;

use crate::control::Mounted;
use crate::question_refs;

/// How long the mail has to say which agents could not be woken. A look of the questions has five seconds for everything.
const MAIL_WITHIN: Duration = Duration::from_secs(2);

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
            mail_not_known: BTreeSet::new(),
        };
        // Without the mail nobody was to be woken, and a slow one keeps nobody else off the list.
        if let Some(mail) = self.mounted.mail.get() {
            let resting: Vec<_> = waiting.resting.into_iter().map(resting).collect();
            let rest: BTreeSet<_> = resting.iter().map(|it| it.session.clone()).collect();
            let not_woken = tokio::time::timeout(MAIL_WITHIN, mail.not_woken(resting)).await;
            let not_woken = not_woken.ok().flatten().unwrap_or_else(|| NotWoken {
                all: Vec::new(),
                not_known: rest,
            });
            let all = not_woken.all.into_iter().map(could_not_be_woken);
            seen.all.extend(all);
            seen.mail_not_known = not_woken.not_known;
        }
        Ok(seen)
    }
}

fn resting(agent: RestingAgent) -> Resting {
    Resting {
        session: agent.session,
        address: agent.address,
        agent: AgentProcess {
            run: agent.run,
            process: agent.process,
        },
        conversation: agent.conversation,
        since: agent.since,
    }
}

fn could_not_be_woken((agent, since): (Resting, DateTime<Utc>)) -> InTerminal {
    InTerminal {
        session: agent.session,
        address: Some(agent.address),
        helper: None,
        on: StandsStillOn::Mail,
        wants: None,
        since,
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
        wants: waits.wants.and_then(|it| WantsToRun::new(it.as_str())),
        since: waits.since,
    }
}
