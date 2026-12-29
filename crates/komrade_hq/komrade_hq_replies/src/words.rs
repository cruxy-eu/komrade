//! What a view says of a draft, in words.

use crate::draft::{ChosenOption, Standing};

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

/// What is said of an option that went because its question does not wait any more.
pub fn went(option: &ChosenOption) -> String {
    let says = option.says.as_str();
    format!(
        "Option {}, “{says}”, is not chosen any more.",
        option.number
    )
}
