use komrade_kernel::{QuestionId, QuestionKey};

/// The question that the dialog `dialog` asks, by the ID that its agent CLI gives it in the start `run` of the agent. An
/// agent CLI may number its dialogs anew in each start.
///
/// It is the same one each time, so whoever says that the dialog ended names the question that was asked, and nobody has to
/// keep which dialog asks which. What the dialog asks is no part of it: two that ask the same are two questions.
pub fn question_of_dialog(run: &str, dialog: &str) -> QuestionKey {
    let mut hasher = blake3::Hasher::new();
    // Of one length, so that no other run and dialog are the same text in a row.
    hasher.update(blake3::hash(run.as_bytes()).as_bytes());
    hasher.update(dialog.as_bytes());
    let mut bytes = [0; 4 * QuestionKey::LENGTH];
    hasher.finalize_xof().fill(&mut bytes);
    let all = QuestionId::CHARACTERS.as_bytes();
    let characters = bytes.chunks(4).map(|four| {
        let number = four
            .iter()
            .fold(0, |sum, byte| sum * 256 + usize::from(*byte));
        char::from(all[number % all.len()])
    });
    let key = "q-".chars().chain(characters).collect::<String>();
    QuestionKey::new(&key).expect("as many of its characters as it has")
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_dialog_with_the_same_number_in_another_start_asks_another_question() {
        let one = question_of_dialog("a-start", "1");
        assert_ne!(one, question_of_dialog("another-start", "1"));
        assert_ne!(one, question_of_dialog("a-start1", ""));
    }
}
