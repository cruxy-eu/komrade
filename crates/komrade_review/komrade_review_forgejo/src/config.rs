//! Which Forgejo is asked, how, and what it knows me by.

use std::fmt;
use std::time::Duration;

use komrade_review::ForgeHost;
use reqwest::Url;
use reqwest::header::HeaderValue;

/// How one Forgejo is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgejoConfig {
    /// The host that the remotes of its repositories name.
    pub host: ForgeHost,
    pub address: ForgejoAddress,
    /// The most open pull requests that are read whole: `review.pull_request_limit`.
    pub pull_request_limit: usize,
    /// How many pull requests of a repository are read to find those of some branches, the ones that changed last. No
    /// question asks for those of one branch: the oldest Forgejo that is supported has none.
    pub recent_pull_requests: usize,
    /// How many of those that were merged from one branch are named, the ones that changed last: a name such as `develop`
    /// can have had any number of them, and each one is a request.
    pub merges_per_branch: usize,
    /// How many titles one search brings.
    pub titles_per_search: usize,
    /// How many pages of one list are read before it is taken for one without an end.
    pub pages_per_list: usize,
    /// How many requests are with it at once, over everything that it is asked.
    pub at_once: usize,
    /// How long one answer may take.
    pub timeout: Duration,
    /// How long connecting may take of that.
    pub connect_timeout: Duration,
    /// How long to wait when it asks to wait and names no time.
    pub wait_when_unsaid: Duration,
}

impl ForgejoConfig {
    pub fn new(host: ForgeHost, address: ForgejoAddress) -> Self {
        Self {
            host,
            address,
            pull_request_limit: 200,
            recent_pull_requests: 100,
            merges_per_branch: 10,
            titles_per_search: 20,
            pages_per_list: 50,
            at_once: 6,
            timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            wait_when_unsaid: Duration::from_secs(60),
        }
    }
}

/// Where a Forgejo is served, with its port and its path when it has them: `https://home.lan/git`.
///
/// Over `http://` everybody on the way reads the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgejoAddress(Url);

/// What can be wrong with a [`ForgejoAddress`]. None repeats it: there may be a password in it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgejoAddressError {
    #[error("the address of a Forgejo begins with `https://` or `http://` and names a host")]
    NotOfTheWeb,
    #[error(
        "the address of a Forgejo names no user and no password: komrade signs in with a token"
    )]
    WithUser,
    #[error("the address of a Forgejo ends with its path, without a `?` or a `#`")]
    WithQuery,
}

impl ForgejoAddress {
    /// # Errors
    ///
    /// The case of [`ForgejoAddressError`] for which it is none.
    pub fn new(address: &str) -> Result<Self, ForgejoAddressError> {
        let url = Url::parse(address).map_err(|_| ForgejoAddressError::NotOfTheWeb)?;
        if !matches!(url.scheme(), "https" | "http") {
            return Err(ForgejoAddressError::NotOfTheWeb);
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(ForgejoAddressError::WithUser);
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(ForgejoAddressError::WithQuery);
        }
        Ok(Self(url))
    }

    /// Where its API is.
    pub(crate) fn api(&self) -> Url {
        let mut api = self.0.clone();
        if let Ok(mut path) = api.path_segments_mut() {
            path.pop_if_empty().extend(["api", "v1"]);
        }
        api
    }
}

/// What a Forgejo knows me by. No `Debug` and no error says it.
#[derive(Clone, PartialEq, Eq)]
pub struct ForgejoToken(String);

/// What can be wrong with a [`ForgejoToken`]. None repeats it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgejoTokenError {
    #[error("the token is empty")]
    Empty,
    #[error(
        "a token is one word, and this one has a line break, a space or another such character within"
    )]
    NotOneWord,
}

impl ForgejoToken {
    /// `token` without the white space around it, as at the end of a file.
    ///
    /// # Errors
    ///
    /// The case of [`ForgejoTokenError`] for which it is none.
    pub fn new(token: &str) -> Result<Self, ForgejoTokenError> {
        let token = token.trim();
        if token.is_empty() {
            return Err(ForgejoTokenError::Empty);
        }
        if !token.chars().all(|it| it.is_ascii_graphic()) {
            return Err(ForgejoTokenError::NotOneWord);
        }
        Ok(Self(token.to_owned()))
    }

    /// It as the header that signs a request, which no log of the HTTP client shows.
    pub(crate) fn header(&self) -> Result<HeaderValue, ForgejoTokenError> {
        let header = HeaderValue::from_str(&format!("token {}", self.0));
        let mut header = header.map_err(|_| ForgejoTokenError::NotOneWord)?;
        header.set_sensitive(true);
        Ok(header)
    }
}

impl fmt::Debug for ForgejoToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForgejoToken(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_one_word_and_nothing_repeats_it() {
        let token = ForgejoToken::new("t0ps3cret\n").unwrap();
        assert_eq!(token, ForgejoToken::new("t0ps3cret").unwrap());
        assert!(token.header().unwrap().is_sensitive());
        assert_eq!(ForgejoToken::new(" \n"), Err(ForgejoTokenError::Empty));
        for wrong in ["t0ps3cret\nmore", "t0ps3cret\r\nX-Other: 1", "t0p s3cret"] {
            let refused = ForgejoToken::new(wrong).unwrap_err();
            assert_eq!(refused, ForgejoTokenError::NotOneWord);
            assert!(refused.to_string().contains("line break"), "{refused}");
        }
        assert_eq!(format!("{token:?}"), "ForgejoToken(..)");
    }

    #[test]
    fn an_address_is_of_the_web_and_names_no_user() {
        let api = |address: &str| ForgejoAddress::new(address).map(|it| it.api().to_string());

        for address in ["https://home.lan/git", "https://home.lan/git/"] {
            assert_eq!(api(address).unwrap(), "https://home.lan/git/api/v1");
        }
        assert_eq!(
            api("http://home.lan:3000").unwrap(),
            "http://home.lan:3000/api/v1"
        );
        for address in ["home.lan", "ssh://git@home.lan", ""] {
            assert_eq!(api(address), Err(ForgejoAddressError::NotOfTheWeb));
        }
        for address in [
            "https://tom:t0ps3cret@home.lan",
            "https://t0ps3cret@home.lan",
        ] {
            let refused = api(address).unwrap_err();
            assert_eq!(refused, ForgejoAddressError::WithUser);
            assert!(!format!("{refused} {refused:?}").contains("t0ps3cret"));
        }
        let with_query = api("https://home.lan/?token=t0ps3cret");
        assert_eq!(with_query, Err(ForgejoAddressError::WithQuery));
    }
}
