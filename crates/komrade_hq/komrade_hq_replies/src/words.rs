//! What a view says of a draft, in words.

use komrade_walkie_talkie_api::Reaches;

use crate::draft::Standing;

/// Why a draft is still there, or nothing while I write it.
pub fn standing(standing: &Standing) -> Option<String> {
    match standing {
        Standing::Writing => None,
        Standing::Sending => Some("Sending…".to_owned()),
        Standing::MayBeSent { reason } => Some(format!(
            "It may have been sent: {reason}. HQ tries again by itself, and it is sent once."
        )),
        Standing::NotSent { reason } => Some(format!("It was not sent: {reason}.")),
        Standing::Damaged { reason } => Some(format!(
            "It was sent, and cannot be read any more: {reason}. HQ does not send it again."
        )),
    }
}

/// What a toast is called about something that I sent, and that nobody reads now: [`nobody_reads`] says why.
pub const NOBODY_READS: &str = "No agent reads it now";

/// Why nobody reads now what I sent. Nothing when somebody does, or when it is not known.
pub fn nobody_reads(reaches: &Reaches) -> Option<String> {
    match reaches {
        Reaches::Me | Reaches::Session { .. } | Reaches::NotKnown | Reaches::Unknown => None,
        // An agent that I started by hand is unknown to komrade.
        Reaches::NoAgent { session } => Some(format!(
            "No agent of komrade runs in {session}. It waits for one that starts there."
        )),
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
