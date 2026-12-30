//! How a hook that waits asks the daemon, one question after the other, for as long as somebody may answer.

use std::time::Duration;

use backon::ExponentialBuilder;
use komrade_control_client::SendError;

/// How long one question may take. The daemon answers it within 20 seconds.
pub const ROUND_WITHIN: Duration = Duration::from_secs(25);

/// The daemon is away, or does not answer now.
pub struct NotNow;

/// After how long it asks a daemon again that does not answer.
pub fn pauses() -> ExponentialBuilder {
    ExponentialBuilder::default()
        .with_min_delay(Duration::from_millis(100))
        .with_max_delay(Duration::from_secs(5))
        .with_jitter()
        .without_max_times()
}

/// What `error` makes of the question: it `ends` when the daemon does not know the feature, or not what is said to it. It
/// does not learn it while the hook waits.
pub fn may_be_back<T>(error: &SendError, ends: T) -> Result<T, NotNow> {
    match error {
        SendError::NotServed { .. } | SendError::NotRead { .. } | SendError::Unreadable => Ok(ends),
        SendError::Unreachable
        | SendError::Unanswered { .. }
        | SendError::NotProven { .. }
        | SendError::Unavailable { .. } => Err(NotNow),
    }
}
