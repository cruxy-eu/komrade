//! The repositories that were named for a factory.

use std::collections::BTreeMap;

use komrade_kernel::{NamedRepository, Repository};

/// The repositories that I named for a factory, each once, with the URL it was named by when there was one.
///
/// A repository that is named twice has the URL that was named last, also when it is named without one after that.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamedRepositories(BTreeMap<Repository, NamedRepository>);

impl NamedRepositories {
    /// Each of them, by the repository it names.
    pub fn iter(&self) -> impl Iterator<Item = &NamedRepository> {
        self.0.values()
    }
}

impl<T: Into<NamedRepository>> FromIterator<T> for NamedRepositories {
    fn from_iter<I: IntoIterator<Item = T>>(named: I) -> Self {
        let mut repositories = BTreeMap::new();
        for one in named.into_iter().map(Into::into) {
            if one.url().is_some() || !repositories.contains_key(one.repository()) {
                repositories.insert(one.repository().clone(), one);
            }
        }
        Self(repositories)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_there_once_with_the_url_that_was_named_last() {
        let named: NamedRepositories = [
            "github.com/acme/widgets",
            "https://github.com/acme/widgets",
            "git@github.com:acme/widgets.git",
            "github.com/acme/widgets",
            "github.com/acme/docs",
        ]
        .into_iter()
        .map(|text| text.parse::<NamedRepository>().expect("a repository"))
        .collect();

        assert_eq!(
            named.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["github.com/acme/docs", "git@github.com:acme/widgets.git"]
        );
    }
}
