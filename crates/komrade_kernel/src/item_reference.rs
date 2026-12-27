use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::Repository;

/// The number of a pull request or an issue. A repository gives each number once, to one of either.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemNumber(NonZeroU64);

/// What can be wrong with an [`ItemNumber`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the pull requests and the issues of a repository are numbered from 1")]
pub struct ItemNumberError;

impl ItemNumber {
    pub fn new(number: u64) -> Result<Self, ItemNumberError> {
        NonZeroU64::new(number).map(Self).ok_or(ItemNumberError)
    }

    pub fn get(self) -> u64 {
        self.0.get()
    }
}

impl fmt::Display for ItemNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What names a pull request or an issue when it is all that I type: its number, or a link to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemReference {
    /// `#1234`, or `1234`: of whichever repository has it.
    Number { number: ItemNumber },
    /// `kp#1234`: of the repository that has this code, or this name.
    InRepository { called: String, number: ItemNumber },
    /// `https://github.com/acme/widgets/pull/1234`, whichever page of it.
    Link {
        repository: Repository,
        number: ItemNumber,
    },
}

/// Why a text is no [`ItemReference`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ItemReferenceError {
    #[error("it is neither a number nor a link")]
    NeitherNumberNorLink,
    #[error("the link leads to no pull request and no issue")]
    LinkToNoItem,
    #[error("a link stands alone: type nothing next to it")]
    LinkAmongWords,
}

impl FromStr for ItemReference {
    type Err = ItemReferenceError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let is_link = |word: &str| word.starts_with("https://") || word.starts_with("http://");
        if text.split_whitespace().any(is_link) {
            return if text.contains(char::is_whitespace) {
                Err(ItemReferenceError::LinkAmongWords)
            } else {
                linked(text).ok_or(ItemReferenceError::LinkToNoItem)
            };
        }
        let (called, number) = text.split_once('#').unwrap_or(("", text));
        let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        let number = numbered(number).filter(|_| called.chars().all(is_name));
        match (number, called) {
            (None, _) => Err(ItemReferenceError::NeitherNumberNorLink),
            (Some(number), "") => Ok(Self::Number { number }),
            (Some(number), called) => Ok(Self::InRepository {
                called: called.to_lowercase(),
                number,
            }),
        }
    }
}

fn numbered(text: &str) -> Option<ItemNumber> {
    let is_number = text.chars().all(|c| c.is_ascii_digit());
    ItemNumber::new(text.parse().ok().filter(|_| is_number)?).ok()
}

/// What `link` leads to: `/pull/12` or `/issues/12` after the path of a repository.
fn linked(link: &str) -> Option<ItemReference> {
    let link = link.split(['?', '#']).next()?;
    let segments: Vec<&str> = link.split('/').collect();
    // The scheme, nothing, the host and an owner come before the name of the repository.
    let at = (5..segments.len()).find(|at| {
        let is_item = matches!(segments[*at], "pull" | "pulls" | "issues");
        is_item && segments.get(at + 1).copied().and_then(numbered).is_some()
    })?;
    let (repository, item) = segments.split_at(at);
    Some(ItemReference::Link {
        repository: Repository::from_remote_url(&repository.join("/")).ok()?,
        number: numbered(item.get(1)?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(number: u64) -> ItemNumber {
        ItemNumber::new(number).expect("a number")
    }

    #[test]
    fn a_number_alone_or_after_a_repository_is_read() {
        for text in ["#1234", "1234", " #1234 "] {
            let number = number(1234);
            assert_eq!(text.parse(), Ok(ItemReference::Number { number }), "{text}");
        }
        for (text, called) in [("kp#12", "kp"), ("Widgets.js#12", "widgets.js")] {
            let expected = ItemReference::InRepository {
                called: called.into(),
                number: number(12),
            };
            assert_eq!(text.parse(), Ok(expected), "{text}");
        }
    }

    #[test]
    fn a_link_to_any_page_of_an_item_is_read() {
        for text in [
            "https://github.com/acme/widgets/pull/12",
            "https://github.com/Acme/Widgets/pull/12/files?w=1#diff-1",
            "https://github.com/acme/widgets/issues/12#issuecomment-3",
            "http://github.com/acme/widgets/pulls/12/",
        ] {
            let expected = ItemReference::Link {
                repository: "github.com/acme/widgets".parse().expect("a repository"),
                number: number(12),
            };
            assert_eq!(text.parse(), Ok(expected), "{text}");
        }
    }

    #[test]
    fn a_link_to_something_else_and_one_among_words_are_told_apart_from_names() {
        for (text, error) in [
            (
                "https://github.com/acme/widgets",
                ItemReferenceError::LinkToNoItem,
            ),
            (
                "https://github.com/acme/widgets/pull/",
                ItemReferenceError::LinkToNoItem,
            ),
            (
                "https://github.com/issues/12",
                ItemReferenceError::LinkToNoItem,
            ),
            (
                "fix https://github.com/acme/widgets/issues/12",
                ItemReferenceError::LinkAmongWords,
            ),
        ] {
            assert_eq!(text.parse::<ItemReference>(), Err(error), "{text}");
        }
        for text in [
            "",
            "#",
            "#0",
            "+12",
            "fix #12 again",
            "0.19",
            "fix/1234",
            "acme/widgets#12",
            "partition metrics",
        ] {
            let error = ItemReferenceError::NeitherNumberNorLink;
            assert_eq!(text.parse::<ItemReference>(), Err(error), "{text}");
        }
    }
}
