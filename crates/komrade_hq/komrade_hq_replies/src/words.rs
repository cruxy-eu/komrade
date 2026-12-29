//! What a view says of a draft, in words.

use komrade_hq_shell::Timestamp;
use komrade_walkie_talkie_api::MailText;

use crate::draft::{ChosenOption, Standing};
use crate::held::Holds;

/// Why a draft is still there at `now`, or nothing while I write it.
pub fn standing(standing: &Standing, now: Timestamp) -> Option<String> {
    match standing {
        Standing::Writing => None,
        Standing::Held(holds) => Some(held(holds, now)),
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

/// What an answer is held for at `now`.
pub fn held(holds: &Holds, now: Timestamp) -> String {
    match holds {
        Holds::Until(at) => {
            let left = (*at - now).num_milliseconds().max(0);
            format!("Leaves in {} s", (left + 999) / 1000)
        }
        Holds::MailIsAway => {
            "Not sent yet: HQ does not hear the daemon. It leaves once it does.".to_owned()
        }
        Holds::NotKnown => {
            "Not sent yet: it is not known whether the question still waits.".to_owned()
        }
    }
}

/// What is said of my answer to the question that this one stands for.
pub fn before(said: &MailText) -> String {
    format!(
        "You answered the question before this one with “{}”. That was not sent.",
        said.as_str()
    )
}

/// What is said of an option that went because its question does not wait any more.
pub fn went(option: &ChosenOption) -> String {
    let says = option.says.as_str();
    format!(
        "Option {}, “{says}”, is not chosen any more.",
        option.number
    )
}
