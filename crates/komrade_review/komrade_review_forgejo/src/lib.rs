//! Forgejo as a forge of review: what is asked of one Forgejo over its API, answered in review's words.
//!
//! [`ForgejoClient`] asks when it is told to, and never by itself. The feed over it, which says when, comes next.
//!
//! What it asks is written after the documentation of Forgejo and the source of Gitea 1.22, the last version whose API
//! Forgejo promises to follow. It was not tried against a real Forgejo yet.
//!
//! # IO
//!
//! This crate is part of the IO edge: [`ForgejoClient`] awaits its Forgejo over HTTP, and reads the system clock. What an
//! answer means is sans-IO code, in the modules `answer` and `words`.

mod answer;
mod client;
mod words;

pub use client::{ForgejoClient, ForgejoClientError, ForgejoConfig, ForgejoToken};
