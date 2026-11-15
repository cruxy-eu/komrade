//! What komrade's machines say to each other, and how it is written as
//! bytes.
//!
//! Nothing here knows how the bytes travel; that is `komrade-net`. Speaking
//! another protocol is replacing this crate.

mod pair;

pub use pair::{PairAnswer, PairRefused, PairRequest};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("the message is not what this protocol expects")]
pub struct ProtocolError;
