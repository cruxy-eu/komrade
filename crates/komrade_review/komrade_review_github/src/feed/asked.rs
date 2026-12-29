//! How a question to GitHub ended, in the words of review.

use exn::Exn;
use komrade_github::{Answer, AskError, Spent};
use komrade_review::{AskOutcome, Points};

/// How the question ended that `answer` answers, or `None` when GitHub was not asked.
///
/// What GitHub said when it refused stays in the log: it may hold what somebody wrote.
pub(crate) fn outcome<T>(answer: &Result<Answer<T>, Exn<AskError>>) -> Option<AskOutcome> {
    let spent = match answer {
        Ok(answer) => answer.spent,
        Err(error) => {
            return Some(match **error {
                AskError::NotSignedIn => AskOutcome::NotSignedIn,
                AskError::AskedToWait { until } => AskOutcome::MustWait { until },
                AskError::Unreachable { .. } => AskOutcome::Unreachable,
            });
        }
    };
    let points = match spent {
        Spent::Nothing => return None,
        Spent::NotSaid => None,
        Spent::Points { cost, left } => Some(Points {
            cost,
            remaining: left.remaining,
            limit: left.limit,
            resets_at: left.resets_at,
        }),
    };
    Some(AskOutcome::Answered { points })
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, TimeZone, Utc};
    use komrade_github::Budget;

    use super::*;

    fn at_two() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 30, 14, 0, 0).unwrap()
    }

    #[test]
    fn an_answer_says_what_it_cost_or_that_nobody_knows_and_what_was_not_asked_is_no_question() {
        let of = |spent| outcome(&Ok(Answer { found: (), spent }));
        let left = Budget {
            limit: 5000,
            remaining: 4943,
            resets_at: at_two(),
        };
        let points = Points {
            cost: 2,
            remaining: 4943,
            limit: 5000,
            resets_at: at_two(),
        };

        assert_eq!(
            of(Spent::Points { cost: 2, left }),
            Some(AskOutcome::Answered {
                points: Some(points)
            })
        );
        assert_eq!(
            of(Spent::NotSaid),
            Some(AskOutcome::Answered { points: None })
        );
        assert_eq!(of(Spent::Nothing), None);
    }

    #[test]
    fn a_question_without_an_answer_says_why_and_repeats_no_word_of_github() {
        let of = |error| outcome::<()>(&Err(Exn::new(error)));
        let reason = "GitHub refused the question: acme wants a sign-on".into();

        assert_eq!(of(AskError::NotSignedIn), Some(AskOutcome::NotSignedIn));
        assert_eq!(
            of(AskError::AskedToWait { until: at_two() }),
            Some(AskOutcome::MustWait { until: at_two() })
        );
        assert_eq!(
            of(AskError::Unreachable { reason }),
            Some(AskOutcome::Unreachable)
        );
    }
}
