use crate::{MachineId, Machines};
use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler};
use komrade_protocol::{PairAnswer, PairRefused, PairRequest, ProtocolError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Invite {
    secret: [u8; 32],
    expires: Instant,
}

/// A ticket that was used up.
pub(crate) struct Redeemed(Option<Invite>);

/// The one ticket a machine has out, if any. It pairs once.
pub(crate) struct Invites {
    lasting: Duration,
    open: Mutex<Option<Invite>>,
}

impl Invites {
    pub fn new(lasting: Duration) -> Self {
        Self {
            lasting,
            open: Mutex::new(None),
        }
    }

    /// Hand out a new secret; the one handed out before no longer pairs.
    pub fn open(&self) -> [u8; 32] {
        let secret: [u8; 32] = rand::random();
        *self.lock() = Some(Invite {
            secret,
            expires: Instant::now() + self.lasting,
        });
        secret
    }

    /// Use up the open ticket, if `secret` is its secret. What comes back
    /// can be [`reopen`](Self::reopen)ed.
    pub fn redeem(&self, secret: &[u8; 32]) -> Result<Redeemed, PairRefused> {
        let mut open = self.lock();
        let Some(invite) = open.as_ref() else {
            return Err(PairRefused::NotPairing);
        };
        if Instant::now() >= invite.expires {
            *open = None;
            return Err(PairRefused::Expired);
        }
        if !Self::same(&invite.secret, secret) {
            return Err(PairRefused::WrongSecret);
        }
        Ok(Redeemed(open.take()))
    }

    /// Let a redeemed ticket pair after all, for as long as it had left,
    /// unless another ticket was handed out since.
    pub fn reopen(&self, redeemed: Redeemed) {
        let mut open = self.lock();
        if open.is_none() {
            *open = redeemed.0;
        }
    }

    /// Compares all of both, so the time taken says nothing about where
    /// they differ.
    fn same(a: &[u8; 32], b: &[u8; 32]) -> bool {
        a.iter().zip(b).fold(0, |differs, (a, b)| differs | (a ^ b)) == 0
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Invite>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Answers a machine that asks to be paired: the secret of the open ticket
/// is what lets it in, as nobody is trusted yet.
pub(crate) struct PairHandler {
    pub invites: Arc<Invites>,
    pub machines: Machines,
}

/// Written by hand so the open ticket's secret never reaches a log.
impl std::fmt::Debug for PairHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairHandler")
    }
}

impl PairHandler {
    /// How long a machine gets to ask and to take its answer.
    const ANSWER_WAIT: Duration = Duration::from_secs(20);

    /// A machine that is trusted already is told so again, whatever ticket
    /// it holds: it gains nothing but where it can be reached now, and a
    /// machine that never got the first answer can ask once more.
    fn pair(
        invites: &Invites,
        machines: &Machines,
        asking: MachineId,
        request: PairRequest,
    ) -> Result<(), PairRefused> {
        let redeemed = match invites.redeem(&request.secret) {
            Ok(redeemed) => Some(redeemed),
            Err(_) if machines.allows(asking) => None,
            Err(refused) => return Err(refused),
        };
        match machines.add_reported(&request.name, asking, request.relay_url) {
            Ok(added) => {
                tracing::info!(name = %added.name, id = %added.id, "paired with a machine");
                Ok(())
            }
            Err(e) => {
                tracing::warn!("could not keep a paired machine: {e:?}");
                let Some(redeemed) = redeemed else {
                    return Ok(());
                };
                invites.reopen(redeemed);
                Err(PairRefused::NotKept)
            }
        }
    }
}

impl ProtocolHandler for PairHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        match tokio::time::timeout(Self::ANSWER_WAIT, self.answer(&connection)).await {
            Ok(answered) => answered,
            Err(_) => {
                connection.close(408u32.into(), b"too slow");
                Ok(())
            }
        }
    }
}

impl PairHandler {
    async fn answer(&self, connection: &Connection) -> Result<(), AcceptError> {
        let asking = MachineId(connection.remote_id());
        let (mut send, mut recv) = connection.accept_bi().await?;
        let bytes = recv
            .read_to_end(PairRequest::MESSAGE_LIMIT)
            .await
            .map_err(AcceptError::from_err)?;
        let Ok(request) = PairRequest::decode(&bytes) else {
            connection.close(400u32.into(), b"not a pairing request");
            return Err(AcceptError::from_err(ProtocolError));
        };
        let (invites, machines) = (Arc::clone(&self.invites), self.machines.clone());
        // The machines are kept in a file; reading and writing it waits.
        let paired =
            tokio::task::spawn_blocking(move || Self::pair(&invites, &machines, asking, request))
                .await
                .unwrap_or(Err(PairRefused::NotKept));
        let answer = PairAnswer(paired).encode();
        send.write_all(&answer)
            .await
            .map_err(AcceptError::from_err)?;
        send.finish().map_err(AcceptError::from_err)?;
        connection.closed().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_pairs_once() {
        let invites = Invites::new(Duration::from_secs(60));
        let secret = invites.open();

        assert_eq!(invites.redeem(&secret).map(drop), Ok(()));
        assert_eq!(
            invites.redeem(&secret).map(drop),
            Err(PairRefused::NotPairing)
        );
    }

    #[test]
    fn nothing_pairs_before_a_ticket_is_out() {
        let invites = Invites::new(Duration::from_secs(60));

        assert_eq!(
            invites.redeem(&[0; 32]).map(drop),
            Err(PairRefused::NotPairing)
        );
    }

    #[test]
    fn a_wrong_secret_leaves_the_ticket_open() {
        let invites = Invites::new(Duration::from_secs(60));
        let secret = invites.open();

        assert_eq!(
            invites.redeem(&[0; 32]).map(drop),
            Err(PairRefused::WrongSecret)
        );
        assert_eq!(invites.redeem(&secret).map(drop), Ok(()));
    }

    #[test]
    fn an_expired_ticket_does_not_pair() {
        let invites = Invites::new(Duration::ZERO);
        let secret = invites.open();

        assert_eq!(invites.redeem(&secret).map(drop), Err(PairRefused::Expired));
    }

    #[test]
    fn a_reopened_ticket_pairs_after_all() {
        let invites = Invites::new(Duration::from_secs(60));
        let secret = invites.open();
        let redeemed = invites.redeem(&secret).unwrap();

        invites.reopen(redeemed);

        assert_eq!(invites.redeem(&secret).map(drop), Ok(()));
    }

    #[test]
    fn a_reopened_ticket_does_not_replace_a_newer_one() {
        let invites = Invites::new(Duration::from_secs(60));
        let first = invites.open();
        let redeemed = invites.redeem(&first).unwrap();
        let second = invites.open();

        invites.reopen(redeemed);

        assert_eq!(
            invites.redeem(&first).map(drop),
            Err(PairRefused::WrongSecret)
        );
        assert_eq!(invites.redeem(&second).map(drop), Ok(()));
    }

    #[test]
    fn a_new_ticket_replaces_the_one_before() {
        let invites = Invites::new(Duration::from_secs(60));
        let first = invites.open();
        let second = invites.open();

        assert_eq!(
            invites.redeem(&first).map(drop),
            Err(PairRefused::WrongSecret)
        );
        assert_eq!(invites.redeem(&second).map(drop), Ok(()));
    }
}
