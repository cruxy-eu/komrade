use crate::{AnsweredWhere, OpenQuestion, OpenQuestions, StandsStillOn};

/// How many agents wait for me, by what they want. Whoever shows a number counts with this, so all show the same one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Waiting {
    pub questions: usize,
    pub permissions: usize,
    pub logins: usize,
    /// Those that have mail and could not be woken for it.
    pub not_woken: usize,
    /// What their agent CLI does not say.
    pub others: usize,
}

impl Waiting {
    pub fn total(self) -> usize {
        let Self {
            questions,
            permissions,
            logins,
            not_woken,
            others,
        } = self;
        questions + permissions + logins + not_woken + others
    }
}

impl OpenQuestion {
    /// Whether it is my turn. One that I answered waits for its agent, until nobody is there to take the answer.
    pub fn waits_for_me(&self) -> bool {
        self.sent.is_none() || self.answered == AnsweredWhere::InItsTerminal
    }
}

impl OpenQuestions {
    pub fn waiting(&self) -> Waiting {
        let questions = self.questions.iter().filter(|it| it.waits_for_me());
        let mut waiting = Waiting {
            questions: questions.count(),
            ..Waiting::default()
        };
        for it in &self.in_terminals {
            *match it.on {
                StandsStillOn::Question => &mut waiting.questions,
                StandsStillOn::Permission => &mut waiting.permissions,
                StandsStillOn::Login => &mut waiting.logins,
                StandsStillOn::Mail => &mut waiting.not_woken,
                StandsStillOn::NotSaid | StandsStillOn::Unknown => &mut waiting.others,
            } += 1;
        }
        waiting
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn question(sent: serde_json::Value, answered: &str) -> OpenQuestion {
        let question = json!({
            "id": "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8",
            "asker": { "session": "a1b2c3d4" },
            "standing": "stands-still",
            "asked": { "kind": "choice", "parts": [] },
            "asked_at": "2026-12-29T14:02:11Z",
            "sent": sent,
            "answered": answered,
        });
        serde_json::from_value(question).unwrap()
    }

    #[test]
    fn a_question_that_i_answered_waits_for_me_again_once_nobody_takes_the_answer() {
        let sent = json!({ "given": [], "at": "2026-12-29T14:02:11Z" });

        assert!(question(json!(null), "here").waits_for_me());
        assert!(!question(sent.clone(), "here").waits_for_me());
        assert!(question(sent, "in-its-terminal").waits_for_me());
    }

    #[test]
    fn who_asks_in_a_terminal_counts_by_what_they_want() {
        let on = |on| json!({ "asker": { "session": "a1b2c3d4" }, "on": on, "since": "2026-12-29T14:02:11Z" });
        let list = OpenQuestions {
            questions: vec![question(json!(null), "here")],
            in_terminals: serde_json::from_value(json!([
                on("question"),
                on("permission"),
                on("login"),
                on("mail"),
                on("not-said"),
                on("a later one"),
            ]))
            .unwrap(),
            ..OpenQuestions::default()
        };

        let waiting = list.waiting();

        let expected = Waiting {
            questions: 2,
            permissions: 1,
            logins: 1,
            not_woken: 1,
            others: 2,
        };
        assert_eq!((waiting, waiting.total()), (expected, 7));
    }
}
