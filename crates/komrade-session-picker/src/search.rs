/// What the user typed to narrow the list down: words, in any order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Query {
    words: Vec<String>,
}

impl Query {
    pub(crate) fn new(typed: &str) -> Self {
        Self {
            words: typed
                .to_lowercase()
                .split_whitespace()
                .map(str::to_string)
                .collect(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether every word is somewhere in one of `fields`, whatever the
    /// case. Each word may be in another field.
    pub(crate) fn matches<S: AsRef<str>>(&self, fields: &[S]) -> bool {
        let fields: Vec<String> = fields
            .iter()
            .map(|field| field.as_ref().to_lowercase())
            .collect();
        self.words
            .iter()
            .all(|word| fields.iter().any(|field| field.contains(word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_match_in_any_order_and_across_fields() {
        let fields = ["~/git/cruxy/komrade/main", "main", "Fix the Picker"];

        assert!(Query::new("komrade main").matches(&fields));
        assert!(Query::new("main komrade").matches(&fields));
        assert!(Query::new("picker cruxy  FIX").matches(&fields));
        assert!(!Query::new("komrade login").matches(&fields));
    }

    #[test]
    fn an_empty_query_matches_everything() {
        assert!(Query::new("  ").is_empty());
        assert!(Query::new("").matches(&["anything"]));
    }
}
