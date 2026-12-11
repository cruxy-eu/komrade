//! GitHub as a forge of review.
//!
//! GitHub cannot tell komrade anything without a webhook, and komrade uses none, so its feed asks:
//! when it starts to work, when someone starts to look at a pull request and when review asks it to,
//! and never by the clock.
//! Each time it asks one question, page after page: which open pull requests concern me.
//! It reaches GitHub through `komrade_github` alone.
//!
//! | Type | Is |
//! |---|---|
//! | [`GitHubFeed`] | GitHub's feed: what fills review's `PullRequestFeed` for `github.com`. |
//! | [`GitHubFeedConfig`] | How it is set up: its host, and the most pull requests it reads. |
//!
//! # IO
//!
//! This crate is part of the IO edge: [`GitHubFeed`] runs a task on Tokio, awaits GitHub, and reads the system clock.
//! Which questions an event leads to, and what an answer changes in the set the feed holds, is sans-IO code,
//! in the module `feed`.

mod adapter;
mod feed;

pub use adapter::GitHubFeed;
pub use feed::GitHubFeedConfig;
