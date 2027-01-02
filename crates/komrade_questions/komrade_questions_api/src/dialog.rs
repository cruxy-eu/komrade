use komrade_kernel::QuestionId;
use serde::{Deserialize, Serialize};

use crate::{Ask, DialogEnded};

/// What the hooks of an agent leave on disk of one dialog that asks me something. They tell the daemon as well, and once:
/// one that was away, too slow, or gone before it saved that, has it from there.
///
/// `{ "is": "ended", "ask": { … }, "ended": { … } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum LeftDialog {
    /// No end of it is known.
    Open { ask: Ask },
    /// It ended, and with what is not known to be in the decision log.
    Ended {
        /// Missing when what it asks was not left.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ask: Option<Ask>,
        ended: DialogEnded,
    },
    /// It ended, and the decision log has it. Its hook that waits still has to see that it is over.
    Kept { id: QuestionId },
}

impl LeftDialog {
    pub fn id(&self) -> &QuestionId {
        match self {
            Self::Open { ask } => &ask.id,
            Self::Ended { ended, .. } => &ended.id,
            Self::Kept { id } => id,
        }
    }

    /// What is left of it once the decision log has it.
    pub fn kept(self) -> Self {
        match self {
            Self::Ended { ended, .. } => Self::Kept { id: ended.id },
            Self::Open { .. } | Self::Kept { .. } => self,
        }
    }
}

/// The question that the dialog `dialog` asks, by the ID that its agent CLI gives it in the start `run` of the agent. An
/// agent CLI may number its dialogs anew in each start.
///
/// It is the same one each time, so whoever says that the dialog ended names the question that was asked, and nobody has to
/// keep which dialog asks which. What the dialog asks is no part of it: two that ask the same are two questions.
pub fn question_of_dialog(run: &str, dialog: &str) -> QuestionId {
    let mut hasher = blake3::Hasher::new();
    // Of one length, so that no other run and dialog are the same text in a row.
    hasher.update(blake3::hash(run.as_bytes()).as_bytes());
    hasher.update(dialog.as_bytes());
    let mut bytes = [0; 4 * QuestionId::LENGTH];
    hasher.finalize_xof().fill(&mut bytes);
    let all = QuestionId::CHARACTERS.as_bytes();
    let characters = bytes.chunks(4).map(|four| {
        let number = four
            .iter()
            .fold(0, |sum, byte| sum * 256 + usize::from(*byte));
        char::from(all[number % all.len()])
    });
    let id = "q-".chars().chain(characters).collect::<String>();
    QuestionId::new(&id).expect("as many of its characters as it has")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AnsweredWhere, Asked, Facts, Part, Pick, QuestionText, Speaker, Standing};

    #[test]
    fn a_dialog_asks_the_same_question_each_time_and_another_dialog_another_one() {
        let one = question_of_dialog("a-start", "toolu_01TYB6hJTVcYN33XHksECf6M");
        assert_eq!(
            one,
            question_of_dialog("a-start", "toolu_01TYB6hJTVcYN33XHksECf6M")
        );
        assert_ne!(
            one,
            question_of_dialog("a-start", "toolu_01F7yW6VqRCE8zpgDwpUYekX")
        );
    }

    #[test]
    fn a_dialog_is_left_with_what_it_ended_with_until_that_is_kept() {
        let id = question_of_dialog("one", "toolu_1");
        let written = format!(
            r#"{{"is":"ended","ended":{{"id":"{id}","speaker":{{"run":"one","order":20}},"at":"2026-06-25T13:58:20Z","ended":{{"with":"answer","reads":[[{{"answers":[2]}}]]}}}}}}"#
        );
        let left: LeftDialog = serde_json::from_str(&written).unwrap();
        assert_eq!(left.id(), &id);
        assert_eq!(serde_json::to_string(&left).unwrap(), written);
        let kept = serde_json::to_string(&left.kept()).unwrap();
        assert_eq!(kept, format!(r#"{{"is":"kept","id":"{id}"}}"#));
    }

    #[test]
    fn an_open_dialog_is_left_with_what_it_asks() {
        let id = question_of_dialog("one", "toolu_1");
        let ask = Ask {
            id: id.clone(),
            speaker: Speaker {
                run: "one".to_owned(),
                process: None,
                helper: None,
                prompt: None,
                order: 10,
            },
            standing: Standing::StandsStill,
            asked: Asked::Choice {
                parts: vec![Part {
                    text: QuestionText::new("Which colour?"),
                    title: None,
                    background: None,
                    choices: Vec::new(),
                    advice: None,
                    pick: Pick::One,
                    is_cut: false,
                }],
            },
            asked_at: "2026-06-25T13:58:02Z".parse().unwrap(),
            answered: AnsweredWhere::Here,
            facts: Facts::default(),
            code: vec![],
            ticket: None,
        };
        let left = LeftDialog::Open { ask };
        let written = format!(
            r#"{{"is":"open","ask":{{"id":"{id}","speaker":{{"run":"one","order":10}},"standing":"stands-still","asked":{{"kind":"choice","parts":[{{"text":"Which colour?","pick":"one"}}]}},"asked_at":"2026-06-25T13:58:02Z","answered":"here"}}}}"#
        );
        assert_eq!(serde_json::to_string(&left).unwrap(), written);
        assert_eq!(serde_json::from_str::<LeftDialog>(&written).unwrap(), left);
    }

    #[test]
    fn a_dialog_with_the_same_number_in_another_start_asks_another_question() {
        let one = question_of_dialog("a-start", "1");
        assert_ne!(one, question_of_dialog("another-start", "1"));
        assert_ne!(one, question_of_dialog("a-start1", ""));
    }
}
