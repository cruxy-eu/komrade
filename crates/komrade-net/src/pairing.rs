use crate::{MachineId, Machines};
use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler};
use komrade_protocol::{PairAnswer, PairRefused, PairRequest, ProtocolError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// A moment by both clocks of the machine.
///
/// The steady one stands still on some systems while the machine sleeps, and the one on the wall can be set.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moment {
    steady: Instant,
    wall: SystemTime,
}

impl Moment {
    pub fn now() -> Self {
        Self {
            steady: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// Whether `lasting` is over since `earlier`, as either clock says. A wall clock that was set back says nothing.
    fn is_past(self, earlier: Self, lasting: Duration) -> bool {
        let steady = self.steady.saturating_duration_since(earlier.steady);
        let wall = self.wall.duration_since(earlier.wall).unwrap_or_default();
        steady.max(wall) >= lasting
    }
}

struct Invite {
    secret: [u8; 32],
    opened: Moment,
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

    /// Hand out a new secret at `now`; the one handed out before no longer pairs.
    pub fn open(&self, now: Moment) -> [u8; 32] {
        let secret: [u8; 32] = rand::random();
        *self.lock() = Some(Invite {
            secret,
            opened: now,
        });
        secret
    }

    /// Use up the open ticket, if `secret` is its secret. What comes back
    /// can be [`reopen`](Self::reopen)ed.
    pub fn redeem(&self, secret: &[u8; 32], now: Moment) -> Result<Redeemed, PairRefused> {
        let mut open = self.lock();
        let Some(invite) = open.as_ref() else {
            return Err(PairRefused::NotPairing);
        };
        if now.is_past(invite.opened, self.lasting) {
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
        let redeemed = match invites.redeem(&request.secret, Moment::now()) {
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
        let secret = invites.open(Moment::now());

        assert_eq!(invites.redeem(&secret, Moment::now()).map(drop), Ok(()));
        assert_eq!(
            invites.redeem(&secret, Moment::now()).map(drop),
            Err(PairRefused::NotPairing)
        );
    }

    #[test]
    fn nothing_pairs_before_a_ticket_is_out() {
        let invites = Invites::new(Duration::from_secs(60));

        assert_eq!(
            invites.redeem(&[0; 32], Moment::now()).map(drop),
            Err(PairRefused::NotPairing)
        );
    }

    #[test]
    fn a_wrong_secret_leaves_the_ticket_open() {
        let invites = Invites::new(Duration::from_secs(60));
        let secret = invites.open(Moment::now());

        assert_eq!(
            invites.redeem(&[0; 32], Moment::now()).map(drop),
            Err(PairRefused::WrongSecret)
        );
        assert_eq!(invites.redeem(&secret, Moment::now()).map(drop), Ok(()));
    }

    #[test]
    fn an_expired_ticket_does_not_pair() {
        let invites = Invites::new(Duration::ZERO);
        let secret = invites.open(Moment::now());

        assert_eq!(
            invites.redeem(&secret, Moment::now()).map(drop),
            Err(PairRefused::Expired)
        );
    }

    /// The moment that is `steady` after `earlier` by the one clock, and `wall` by the other.
    fn later(earlier: Moment, steady: Duration, wall: Duration) -> Moment {
        Moment {
            steady: earlier.steady + steady,
            wall: earlier.wall + wall,
        }
    }

    #[test]
    fn a_ticket_lasts_as_long_as_it_says_also_when_the_machine_sleeps() {
        let lasting = Duration::from_secs(600);
        let (short, almost) = (Duration::from_secs(5), Duration::from_secs(599));
        let opened = Moment::now();
        let set_back = Moment {
            wall: opened.wall - Duration::from_secs(3600),
            ..opened
        };
        for (what, now, is_over) in [
            ("awake", later(opened, almost, almost), false),
            ("it is over", later(opened, lasting, lasting), true),
            (
                "it slept, and a clock stood",
                later(opened, short, lasting),
                true,
            ),
            (
                "the wall clock was set back",
                later(set_back, almost, almost),
                false,
            ),
            (
                "the same, and it is over",
                later(set_back, lasting, lasting),
                true,
            ),
        ] {
            let invites = Invites::new(lasting);
            let secret = invites.open(opened);

            let paired = invites.redeem(&secret, now).map(drop);

            let expected = if is_over {
                Err(PairRefused::Expired)
            } else {
                Ok(())
            };
            assert_eq!(paired, expected, "{what}");
        }
    }

    #[test]
    fn a_reopened_ticket_lasts_no_longer_than_before() {
        let lasting = Duration::from_secs(600);
        let invites = Invites::new(lasting);
        let opened = Moment::now();
        let secret = invites.open(opened);
        let almost = Duration::from_secs(599);
        let redeemed = invites
            .redeem(&secret, later(opened, almost, almost))
            .unwrap();

        invites.reopen(redeemed);

        let over = invites.redeem(&secret, later(opened, lasting, lasting));
        assert_eq!(over.map(drop), Err(PairRefused::Expired));
    }

    #[test]
    fn a_reopened_ticket_pairs_after_all() {
        let invites = Invites::new(Duration::from_secs(60));
        let secret = invites.open(Moment::now());
        let redeemed = invites.redeem(&secret, Moment::now()).unwrap();

        invites.reopen(redeemed);

        assert_eq!(invites.redeem(&secret, Moment::now()).map(drop), Ok(()));
    }

    #[test]
    fn a_reopened_ticket_does_not_replace_a_newer_one() {
        let invites = Invites::new(Duration::from_secs(60));
        let first = invites.open(Moment::now());
        let redeemed = invites.redeem(&first, Moment::now()).unwrap();
        let second = invites.open(Moment::now());

        invites.reopen(redeemed);

        assert_eq!(
            invites.redeem(&first, Moment::now()).map(drop),
            Err(PairRefused::WrongSecret)
        );
        assert_eq!(invites.redeem(&second, Moment::now()).map(drop), Ok(()));
    }

    #[test]
    fn a_new_ticket_replaces_the_one_before() {
        let invites = Invites::new(Duration::from_secs(60));
        let first = invites.open(Moment::now());
        let second = invites.open(Moment::now());

        assert_eq!(
            invites.redeem(&first, Moment::now()).map(drop),
            Err(PairRefused::WrongSecret)
        );
        assert_eq!(invites.redeem(&second, Moment::now()).map(drop), Ok(()));
    }
}
