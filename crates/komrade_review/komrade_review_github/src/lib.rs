//! GitHub as a forge of review.
//!
//! GitHub cannot tell komrade anything without a webhook, and komrade uses none, so its feed asks:
//! when it starts to work, when someone starts to look at a pull request and when review asks it to,
//! and never by the clock.
//! Each time it asks which open pull requests concern me, page after page. Then it asks what was merged from the
//! branches that review looks for, but not when it asked only because someone looks at a pull request. A branch that
//! joins them while the feed works is asked after at once, with no other question.
//! For someone who waits it asks at once, also while it rests: what was merged from a branch, what has a number, its
//! text, and which titles have some words.
//! It merges a pull request when I ask for it, at the head that I saw, and changes nothing else.
//! It reaches GitHub through `komrade_github` alone.
//!
//! | Type | Is |
//! |---|---|
//! | [`GitHubFeed`] | GitHub's feed: what fills review's `PullRequestFeed` for `github.com`. |
//! | [`GitHubMerging`] | Merging there: what fills review's `PullRequestMerge`. |
//! | [`GitHubFeedConfig`] | How it is set up: its host, and the most pull requests it reads. |
//!
//! # IO
//!
//! This crate is part of the IO edge: [`GitHubFeed`] runs a task on Tokio, awaits GitHub, and reads the system clock.
//! Which questions an event leads to, and what an answer changes in the set the feed holds, is sans-IO code,
//! in the module `feed`.

mod adapter;
mod feed;
mod merging;

pub use adapter::GitHubFeed;
pub use feed::GitHubFeedConfig;
pub use merging::GitHubMerging;
