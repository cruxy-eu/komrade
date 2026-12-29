//! What a question took of the points that GitHub gives a login.
//!
//! The headers of an answer have the limit, what is left and when it is reset, and not what the question cost.
//! A field of the query has all four, and costs nothing itself.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;

use super::AskError;

/// The field that each query asks for next to what it is about.
pub(super) const RATE_LIMIT: &str = "rateLimit { cost limit remaining resetAt }";

/// The name of that field in the data of an answer.
pub(super) const RATE_LIMIT_NAME: &str = "rateLimit";

/// What became of a question to GitHub, and what the question took.
#[derive(Debug)]
pub struct Answer<T> {
    /// What GitHub says, or why it says nothing that is of use.
    pub found: exn::Result<T, AskError>,
    /// Known apart from what was found: a question whose answer is of no use cost the same.
    pub spent: Spent,
}

impl<T> Answer<T> {
    /// What is known without a question, or why the question could not be sent.
    pub(super) fn unasked(found: exn::Result<T, AskError>) -> Self {
        Self {
            found,
            spent: Spent::Nothing,
        }
    }

    /// The answer to the same question, with what `read` makes of what was found.
    pub(super) fn and_then<U>(self, read: impl FnOnce(T) -> exn::Result<U, AskError>) -> Answer<U> {
        Answer {
            found: self.found.and_then(read),
            spent: self.spent,
        }
    }
}

/// What one question took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spent {
    /// GitHub was not asked: there was nothing to ask about, or the question never left this machine.
    Nothing,
    /// GitHub was asked, and it is not known what that cost.
    NotSaid,
    Points {
        cost: u32,
        left: Budget,
    },
}

/// The points that a login has until they are given anew, as an answer has them.
///
/// GitHub can count the questions of one login in more than one place, so what is left may go up from one answer to
/// the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub limit: u32,
    pub remaining: u32,
    pub resets_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RateLimit {
    cost: u32,
    limit: u32,
    remaining: u32,
    reset_at: DateTime<Utc>,
}

impl Spent {
    /// Takes what the question cost out of `data`, which then holds only what the question was about.
    ///
    /// Nobody asked for the cost itself, so an answer that has none, or one that cannot be read, is as good as any.
    pub(super) fn take_from(data: &mut Value) -> Self {
        let said = data
            .as_object_mut()
            .and_then(|data| data.remove(RATE_LIMIT_NAME))
            .and_then(|said| serde_json::from_value::<RateLimit>(said).ok());
        said.map_or(Self::NotSaid, |said| Self::Points {
            cost: said.cost,
            left: Budget {
                limit: said.limit,
                remaining: said.remaining,
                resets_at: said.reset_at,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    #[test]
    fn the_cost_is_taken_out_of_the_data_and_the_rest_stays() {
        let mut data = json!({
            "rateLimit": { "cost": 2, "limit": 5000, "remaining": 4968, "resetAt": "2026-12-28T14:51:53Z" },
            "search": { "nodes": [] },
        });

        let spent = Spent::take_from(&mut data);

        assert_eq!(
            spent,
            Spent::Points {
                cost: 2,
                left: Budget {
                    limit: 5000,
                    remaining: 4968,
                    resets_at: Utc.with_ymd_and_hms(2026, 12, 28, 14, 51, 53).unwrap(),
                },
            }
        );
        assert_eq!(data, json!({ "search": { "nodes": [] } }));
    }

    #[test]
    fn data_without_a_cost_that_can_be_read_does_not_say_it_and_loses_nothing_else() {
        let without = [
            json!({ "search": 1 }),
            json!({ "search": 1, "rateLimit": null }),
            json!({ "search": 1, "rateLimit": { "cost": 1 } }),
            json!({ "search": 1, "rateLimit": { "cost": -1, "limit": 1, "remaining": 1, "resetAt": "soon" } }),
        ];

        for mut data in without {
            assert_eq!(Spent::take_from(&mut data), Spent::NotSaid);
            assert_eq!(data, json!({ "search": 1 }));
        }
    }
}
