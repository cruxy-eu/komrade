//! How a question to GitHub ended, in the words of review.

use komrade_github::{Answer, AskError, Spent};
use komrade_review::{AskOutcome, FeedError, Points};

/// How the question ended that `answer` answers, or `None` when GitHub was not asked.
///
/// What GitHub said when it refused stays in the log: it may hold what somebody wrote.
pub(crate) fn outcome<T>(answer: &Answer<T>) -> Option<AskOutcome> {
    let points = match answer.spent {
        Spent::Nothing => return None,
        Spent::NotSaid => None,
        Spent::Points { cost, left } => Some(Points {
            cost,
            remaining: left.remaining,
            limit: left.limit,
            resets_at: left.resets_at,
        }),
    };
    let Err(error) = &answer.found else {
        return Some(AskOutcome::Answered { points });
    };
    Some(match **error {
        AskError::NotSignedIn => AskOutcome::NotSignedIn,
        AskError::AskedToWait { until } => AskOutcome::MustWait { until },
        AskError::NoGh | AskError::Unreachable { .. } => AskOutcome::Unreachable { points },
    })
}

/// Why GitHub gave no answer, in the words of review.
pub(crate) fn feed_error(error: AskError) -> FeedError {
    match error {
        AskError::NotSignedIn => FeedError::NotSignedIn,
        AskError::NoGh => FeedError::ProgramMissing {
            program: "gh".to_owned(),
        },
        AskError::AskedToWait { until } => FeedError::AskedToWait { until },
        AskError::Unreachable { reason } => FeedError::Unreachable { reason },
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, TimeZone, Utc};
    use exn::Exn;
    use komrade_github::Budget;

    use super::*;

    fn at_two() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 30, 14, 0, 0).unwrap()
    }

    /// How a question ends that took `spent` and found nothing for `error`, or something when there is none.
    fn outcome_of(error: Option<AskError>, spent: Spent) -> Option<AskOutcome> {
        let found = error.map_or(Ok(()), |error| Err(Exn::new(error)));
        outcome(&Answer { found, spent })
    }

    fn unreachable() -> AskError {
        AskError::Unreachable {
            reason: "GitHub refused the question: acme wants a sign-on".into(),
        }
    }

    #[test]
    fn a_question_says_what_it_cost_also_when_its_answer_is_of_no_use() {
        let left = Budget {
            limit: 5000,
            remaining: 4943,
            resets_at: at_two(),
        };
        let spent = Spent::Points { cost: 2, left };
        let points = Some(Points {
            cost: 2,
            remaining: 4943,
            limit: 5000,
            resets_at: at_two(),
        });

        for (spent, points) in [(spent, points), (Spent::NotSaid, None)] {
            assert_eq!(
                outcome_of(None, spent),
                Some(AskOutcome::Answered { points })
            );
            assert_eq!(
                outcome_of(Some(unreachable()), spent),
                Some(AskOutcome::Unreachable { points })
            );
        }
    }

    #[test]
    fn a_question_that_github_refused_says_why() {
        assert_eq!(
            outcome_of(Some(AskError::NotSignedIn), Spent::NotSaid),
            Some(AskOutcome::NotSignedIn)
        );
        assert_eq!(
            outcome_of(
                Some(AskError::AskedToWait { until: at_two() }),
                Spent::NotSaid
            ),
            Some(AskOutcome::MustWait { until: at_two() })
        );
    }

    #[test]
    fn a_gh_that_is_not_there_is_not_a_forge_that_cannot_be_reached() {
        let program = "gh".to_owned();
        assert_eq!(
            feed_error(AskError::NoGh),
            FeedError::ProgramMissing { program }
        );
    }

    #[test]
    fn what_github_was_not_asked_is_no_question_whatever_is_known_or_wrong() {
        for error in [
            None,
            Some(AskError::NotSignedIn),
            Some(AskError::NoGh),
            Some(unreachable()),
        ] {
            assert_eq!(outcome_of(error, Spent::Nothing), None);
        }
    }
}
