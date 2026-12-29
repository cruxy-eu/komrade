use komrade_kernel::QuestionId;

/// The question that the dialog `id` asks, by the ID that its agent CLI gives the dialog.
///
/// It is the same one each time, so whoever says that the dialog ended names the question that was asked, and nobody has to
/// keep which dialog asks which. What the dialog asks is no part of it: two that ask the same are two questions.
pub fn question_of_dialog(id: &str) -> QuestionId {
    let all = QuestionId::CHARACTERS.as_bytes();
    let hash = blake3::hash(id.as_bytes());
    let characters = hash.as_bytes().chunks(4).take(QuestionId::LENGTH);
    let characters = characters.map(|four| {
        let number = four
            .iter()
            .fold(0, |sum, byte| sum * 256 + usize::from(*byte));
        char::from(all[number % all.len()])
    });
    let characters: String = characters.collect();
    QuestionId::new(&characters).expect("as many of its characters as it has")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_asks_the_same_question_each_time_and_another_dialog_another_one() {
        let one = question_of_dialog("toolu_01TYB6hJTVcYN33XHksECf6M");
        assert_eq!(one, question_of_dialog("toolu_01TYB6hJTVcYN33XHksECf6M"));
        assert_ne!(one, question_of_dialog("toolu_01F7yW6VqRCE8zpgDwpUYekX"));
    }
}
