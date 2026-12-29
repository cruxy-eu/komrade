//! How the menu bar item says how much waits for me.

use komrade_questions_client::{Terminals, Waiting};

/// What stands next to the icon: nothing when nothing waits.
pub fn number(waiting: Waiting) -> String {
    match waiting.total() {
        0 => String::new(),
        total => total.to_string(),
    }
}

/// `2 questions, 1 permission`, and nothing when it is known that nothing waits.
pub fn description(waiting: Waiting, terminals: Terminals) -> String {
    let Waiting {
        questions,
        permissions,
        logins,
        others,
    } = waiting;
    let counted = [
        (questions, "question", "questions"),
        (permissions, "permission", "permissions"),
        (logins, "login", "logins"),
        (others, "agent waits", "agents wait"),
    ];
    let parts = counted.into_iter().filter(|(count, ..)| *count > 0);
    let parts = parts.map(|(count, one, several)| {
        let noun = if count == 1 { one } else { several };
        format!("{count} {noun}")
    });
    let known = parts.collect::<Vec<_>>().join(", ");
    match (terminals, waiting.total()) {
        (Terminals::Known, _) => known,
        (Terminals::NotKnown, 0) => "Whether an agent waits for you is not known".to_owned(),
        (Terminals::NotKnown, _) => format!("{known}, and maybe more"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use komrade_questions_client::{
        AnsweredWhere, Asked, Asker, InTerminal, OpenQuestion, Part, Pick, Question, QuestionId,
        QuestionText, Sent, StandsStillOn, Timestamp,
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
        assert_eq!(number(Waiting::default()), "");
        assert_eq!(description(Waiting::default(), Terminals::Known), "");
    }

    #[test]
    fn that_nothing_waits_is_not_said_while_that_is_not_known() {
        let one = Waiting {
            permissions: 1,
            ..Waiting::default()
        };

        assert_eq!(
            description(Waiting::default(), Terminals::NotKnown),
            "Whether an agent waits for you is not known"
        );
        assert_eq!(
            description(one, Terminals::NotKnown),
            "1 permission, and maybe more"
        );
    }

    #[test]
    fn the_number_is_of_all_and_the_line_says_what_they_want() {
        let waiting = Waiting {
            questions: 2,
            permissions: 1,
            logins: 0,
            others: 1,
        };

        assert_eq!(number(waiting), "4");
        assert_eq!(
            description(waiting, Terminals::Known),
            "2 questions, 1 permission, 1 agent waits"
        );
    }
}
