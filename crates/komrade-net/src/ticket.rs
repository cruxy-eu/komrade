use crate::{MachineId, NetError};
use iroh::EndpointAddr;
use iroh_tickets::{ParseError, Ticket};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// What a machine hands out to be paired with: where it is reached and the
/// secret that proves the ticket was seen. Whoever has it can pair, once.
#[derive(Clone, Serialize, Deserialize)]
pub struct PairTicket {
    pub(crate) addr: EndpointAddr,
    pub(crate) secret: [u8; 32],
}

#[derive(Serialize, Deserialize)]
enum Wire {
    V1(PairTicket),
}

impl PairTicket {
    /// The machine that handed out the ticket.
    pub fn machine(&self) -> MachineId {
        MachineId(self.addr.id)
    }
}

impl Ticket for PairTicket {
    const KIND: &'static str = "komrade";

    fn encode_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(&Wire::V1(self.clone())).expect("a ticket is always encodable")
    }

    fn decode_bytes(bytes: &[u8]) -> Result<Self, ParseError> {
        let Wire::V1(ticket) = postcard::from_bytes(bytes)?;
        Ok(ticket)
    }
}

impl fmt::Display for PairTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encode_string())
    }
}

/// Never shows the secret.
impl fmt::Debug for PairTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PairTicket({})", self.addr.id.fmt_short())
    }
}

impl FromStr for PairTicket {
    type Err = NetError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::decode_string(text.trim()).map_err(|_| NetError::Ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Identity;

    fn ticket() -> PairTicket {
        PairTicket {
            addr: EndpointAddr::new(Identity::generate().id().0)
                .with_relay_url("https://relay.example".parse().unwrap()),
            secret: [7; 32],
        }
    }

    #[test]
    fn a_ticket_reads_back_what_it_prints() {
        let ticket = ticket();

        let read: PairTicket = ticket.to_string().parse().unwrap();

        assert_eq!(read.addr, ticket.addr);
        assert_eq!(read.secret, ticket.secret);
        assert!(ticket.to_string().starts_with("komrade"));
    }

    #[test]
    fn anything_else_is_not_a_ticket() {
        assert!(matches!(
            "endpointabc".parse::<PairTicket>(),
            Err(NetError::Ticket)
        ));
        assert!(matches!(
            "komrade!!".parse::<PairTicket>(),
            Err(NetError::Ticket)
        ));
    }

    #[test]
    fn printing_for_a_log_leaves_the_secret_out() {
        let shown = format!("{:?}", ticket());

        assert!(!shown.contains("7, 7"));
        assert!(shown.starts_with("PairTicket("));
    }
}
