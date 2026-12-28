/// A pull request or an issue that an agent is told of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeItem {
    /// In full, with its host, so that the agent can find the rest of the item.
    pub repository: String,
    pub number: u64,
    pub title: String,
}

/// What an agent is told first when a workspace starts from `input`, which names `item` if it names one: that item, or
/// my words. A name or a branch alone says nothing to do, so `None` then.
pub fn first_message(input: &str, item: Option<ForgeItem>) -> Option<String> {
    if let Some(item) = item {
        let ForgeItem {
            repository,
            number,
            title,
        } = item;
        return Some(format!("{repository}#{number}: {title}"));
    }
    let input = input.trim();
    input
        .contains(char::is_whitespace)
        .then(|| input.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_names_the_item_or_is_my_words_and_one_word_says_nothing_to_do() {
        let item = ForgeItem {
            repository: "example.com/acme/widgets".to_owned(),
            number: 34,
            title: "retry failed uploads".to_owned(),
        };
        let named = "example.com/acme/widgets#34: retry failed uploads";
        assert_eq!(first_message("#34", Some(item)).as_deref(), Some(named));

        let words = first_message(" retry the uploads\n", None);
        assert_eq!(words.as_deref(), Some("retry the uploads"));
        for name in ["", "login", " feat/live-tail "] {
            assert_eq!(first_message(name, None), None, "{name:?}");
        }
    }
}
