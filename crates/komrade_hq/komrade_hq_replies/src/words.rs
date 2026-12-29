//! What a view says of a draft, in words.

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
