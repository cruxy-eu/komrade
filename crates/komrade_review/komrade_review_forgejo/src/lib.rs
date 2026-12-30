//! Forgejo as a forge of review: what is asked of one Forgejo over its API, answered in review's words.
//!
//! [`ForgejoClient`] asks when it is told to, and never by itself. The feed over it, which says when, comes next.
//!
//! What it asks was compared with what Forgejo 15 and 17 answer. The tests have their answers.
//!
//! # IO
//!
//! This crate is part of the IO edge: [`ForgejoClient`] awaits its Forgejo over HTTP, and reads the system clock. What an
//! answer means is sans-IO code, in the modules `answer` and `words`.

mod answer;
mod client;
mod config;
mod words;

pub use client::{ForgejoClient, ForgejoClientError};
pub use config::{
    ForgejoAddress, ForgejoAddressError, ForgejoConfig, ForgejoToken, ForgejoTokenError,
};
