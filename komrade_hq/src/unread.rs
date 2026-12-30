//! What a toast says when no agent reads what I sent, a message and an answer alike. No feature says it.

use komrade_kernel::SessionAddress;
use komrade_walkie_talkie_client::Reaches;

/// What a toast is called about something that I sent, and that nobody reads now: [`nobody_reads`] says why.
pub(crate) const NOBODY_READS: &str = "No agent reads it now";

/// Why nobody reads now what I sent. Nothing when somebody does, or when it is not known.
pub(crate) fn nobody_reads(reaches: &Reaches) -> Option<String> {
    match reaches {
        Reaches::Me | Reaches::Session { .. } | Reaches::NotKnown | Reaches::Unknown => None,
        Reaches::NoAgent { session } => Some(no_agent_runs_in(Some(session))),
        Reaches::SessionWithoutAddress { session } => Some(format!(
            "{session} has no address now. It waits until that session has one again."
        )),
        Reaches::NobodyYet => Some(
            "No main session is known in that workspace. It waits until there is one.".to_owned(),
        ),
        Reaches::SessionEnded { session } => Some(format!("{session} ended.")),
        Reaches::WorkspaceEnded => Some("That workspace ended.".to_owned()),
    }
}

/// The same of `session`, in which no agent runs, or of one without an address. One that I started by hand is unknown to
/// komrade.
pub(crate) fn no_agent_runs_in(session: Option<&SessionAddress>) -> String {
    let session = session.map_or_else(|| "its session".to_owned(), ToString::to_string);
    format!("No agent of komrade runs in {session}. It waits for one that starts there.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_message_that_nobody_reads_now_has_something_to_say() {
        let session = || "claude@kp/api".parse().unwrap();
        for reaches in [
            Reaches::Me,
            Reaches::Session { session: session() },
            Reaches::NotKnown,
            Reaches::Unknown,
        ] {
            assert_eq!(nobody_reads(&reaches), None, "{reaches:?}");
        }
        assert_eq!(
            nobody_reads(&Reaches::NoAgent { session: session() }).as_deref(),
            Some("No agent of komrade runs in claude@kp/api. It waits for one that starts there.")
        );
        for reaches in [
            Reaches::SessionWithoutAddress { session: session() },
            Reaches::NobodyYet,
            Reaches::SessionEnded { session: session() },
            Reaches::WorkspaceEnded,
        ] {
            assert!(nobody_reads(&reaches).is_some(), "{reaches:?}");
        }
    }
}
