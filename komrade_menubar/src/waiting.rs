//! How much waits for me, as the menu bar item says it.

use komrade_questions_client::{AnsweredWhere, OpenQuestion, OpenQuestions, StandsStillOn};

/// Whether it is my turn. One that I answered waits for its agent, until nobody is there to take the answer.
pub fn waits_for_me(question: &OpenQuestion) -> bool {
    question.sent.is_none() || question.answered == AnsweredWhere::InItsTerminal
}

/// How many agents wait for me, by what they want.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Waiting {
    questions: usize,
    permissions: usize,
    logins: usize,
    /// What their agent CLI does not say.
    others: usize,
}

impl Waiting {
    pub fn of(list: &OpenQuestions) -> Self {
        let on = |wanted: &[StandsStillOn]| {
            let waits = list.in_terminals.iter();
            waits.filter(|it| wanted.contains(&it.on)).count()
        };
        let open = list.questions.iter();
        let open = open.filter(|it| waits_for_me(it));
        Self {
            questions: open.count() + on(&[StandsStillOn::Question]),
            permissions: on(&[StandsStillOn::Permission]),
            logins: on(&[StandsStillOn::Login]),
            others: on(&[StandsStillOn::NotSaid, StandsStillOn::Unknown]),
        }
    }

    pub fn total(self) -> usize {
        self.questions + self.permissions + self.logins + self.others
    }

    /// What stands next to the icon: nothing when nothing waits.
    pub fn number(self) -> String {
        match self.total() {
            0 => String::new(),
            total => total.to_string(),
        }
    }

    /// `2 questions, 1 permission`.
    pub fn description(self) -> String {
        let counted = [
            (self.questions, "question", "questions"),
            (self.permissions, "permission", "permissions"),
            (self.logins, "login", "logins"),
            (self.others, "agent waits", "agents wait"),
        ];
        let parts = counted.into_iter().filter(|(count, ..)| *count > 0);
        let parts = parts.map(|(count, one, several)| {
            let noun = if count == 1 { one } else { several };
            format!("{count} {noun}")
        });
        parts.collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use komrade_questions_client::{
        Asked, Asker, InTerminal, Part, Pick, Question, QuestionId, QuestionText, Sent, Timestamp,
    };

    use super::*;

    pub fn asker(session: &str) -> Asker {
        Asker {
            session: session.into(),
            address: None,
            helper: None,
        }
    }

    pub fn question(id: &str, text: &str) -> OpenQuestion {
        let part = Part {
            text: QuestionText::new(text),
            title: None,
            choices: Vec::new(),
            recommends: None,
            pick: Pick::One,
            is_cut: false,
        };
        OpenQuestion {
            question: Question {
                id: QuestionId::new(id).unwrap(),
                asker: asker("a1b2c3d4"),
                asked: Asked::Choice { parts: vec![part] },
                asked_at: Timestamp::UNIX_EPOCH,
            },
            sent: None,
            answered: AnsweredWhere::Here,
        }
    }

    pub fn answered(question: OpenQuestion) -> OpenQuestion {
        OpenQuestion {
            sent: Some(Sent {
                given: Vec::new(),
                at: Timestamp::UNIX_EPOCH,
            }),
            ..question
        }
    }

    pub fn stands_still(session: &str, on: StandsStillOn) -> InTerminal {
        InTerminal {
            asker: asker(session),
            on,
            since: Timestamp::UNIX_EPOCH,
        }
    }

    #[test]
    fn nothing_is_said_when_nothing_waits() {
        let waiting = Waiting::of(&OpenQuestions::default());

        assert_eq!(waiting.number(), "");
        assert_eq!(waiting.description(), "");
    }

    #[test]
    fn a_question_whose_answer_nobody_takes_waits_for_me_again() {
        let mut question = answered(question("q-4k2m9x7a", "Which colour?"));
        assert!(!waits_for_me(&question));

        question.answered = AnsweredWhere::InItsTerminal;

        assert!(waits_for_me(&question));
    }

    #[test]
    fn who_asks_in_a_terminal_counts_and_a_question_that_i_answered_does_not() {
        let list = OpenQuestions {
            questions: vec![
                question("q-4k2m9x7a", "Which colour?"),
                answered(question("q-4k2m9x7b", "Which fruit?")),
            ],
            in_terminals: vec![
                stands_still("one", StandsStillOn::Question),
                stands_still("two", StandsStillOn::Permission),
                stands_still("three", StandsStillOn::Unknown),
            ],
            over: Vec::new(),
        };
        let waiting = Waiting::of(&list);

        assert_eq!(waiting.number(), "4");
        assert_eq!(
            waiting.description(),
            "2 questions, 1 permission, 1 agent waits"
        );
    }
}
