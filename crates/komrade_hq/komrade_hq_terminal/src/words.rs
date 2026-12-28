//! What the window says of a terminal.

use crate::view::{End, Stand};

/// The button of a terminal that ended.
pub const SHOW_AGAIN: &str = "Show again";

/// How the stream of a terminal stands, or nothing while it is live.
pub fn stand(stand: &Stand) -> Option<String> {
    let words = match stand {
        Stand::Live => return None,
        Stand::Connecting => "Connecting…".to_owned(),
        Stand::Lost { reason } => format!("The connection was lost, trying again: {reason}"),
        Stand::Ended(End::SessionEnded) => "The session ended.".to_owned(),
        Stand::Ended(End::Detached) => "Detached. The session runs on.".to_owned(),
        Stand::Ended(End::NotShown { reason }) => {
            format!("The session cannot be shown: {reason}")
        }
    };
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_terminal_needs_no_words_and_another_says_why() {
        assert_eq!(stand(&Stand::Live), None);
        assert_eq!(
            stand(&Stand::Ended(End::NotShown {
                reason: "tmux does not answer".to_owned()
            })),
            Some("The session cannot be shown: tmux does not answer".to_owned())
        );
    }
}
