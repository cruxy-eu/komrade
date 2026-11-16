use komrade_protocol::PairRefused;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum NetError {
    #[error("could not read or write the secret key at {}", .0.display())]
    Key(PathBuf),
    #[error("could not read or write the machines at {}", .0.display())]
    Machines(PathBuf),
    #[error("a machine named `{0}` already exists")]
    NameTaken(String),
    #[error(
        "`{0}` cannot be a machine's name; start with a letter or digit, then letters, digits, `-`, `_` and `.`"
    )]
    InvalidName(String),
    #[error("no machine named `{0}`")]
    UnknownMachine(String),
    #[error("this is not a komrade pairing ticket")]
    Ticket,
    #[error("this ticket is this machine's own")]
    OwnTicket,
    #[error("`{0}` is not a relay URL")]
    RelayUrl(String),
    #[error("could not start the mesh endpoint")]
    Bind,
    #[error("the relay did not answer, so no other machine can reach this one")]
    Offline,
    #[error("the machine did not answer in time; asking again with the same ticket is safe")]
    Unreachable,
    #[error("the machine refused to pair: {0}")]
    Refused(PairRefused),
}
