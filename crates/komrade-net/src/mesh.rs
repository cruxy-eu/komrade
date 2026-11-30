use crate::pairing::{Invites, PairHandler};
use crate::{Identity, MachineEntry, MachineId, Machines, NetError, PairTicket};
use exn::{Result, ResultExt, bail};
use iroh::endpoint::{Builder, Connection, presets};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, RelayMode, RelayUrl};
use komrade_kernel::MachineName;
use komrade_protocol::{PairAnswer, PairRefused, PairRequest};
use std::sync::Arc;
use std::time::Duration;

/// What a daemon needs to join the mesh.
pub struct MeshOpts {
    pub identity: Identity,
    pub machines: Machines,
    /// What this machine calls itself to the ones it pairs with.
    pub name: String,
    /// The relay other machines find this one through. Without one, nobody
    /// outside its own network reaches it.
    pub relay_url: Option<String>,
}

/// A daemon's place in the mesh: it answers the machines that added it,
/// pairs with new ones and reaches the ones it added.
#[derive(Clone)]
pub struct Mesh {
    inner: Arc<Inner>,
}

struct Inner {
    router: Router,
    machines: Machines,
    invites: Arc<Invites>,
    name: String,
    relay_url: Option<RelayUrl>,
}

impl Mesh {
    /// What trusted machines speak, once paired.
    const MACHINE_ALPN: &[u8] = b"komrade/machine/1";

    /// How long a ticket pairs.
    pub const INVITE_LASTS: Duration = Duration::from_secs(10 * 60);

    /// How long the relay gets to answer before a ticket is handed out.
    const ONLINE_WAIT: Duration = Duration::from_secs(10);

    /// How long pairing with another machine may take.
    const PAIR_WAIT: Duration = Duration::from_secs(20);

    /// How long a machine gets to answer when asked whether it is there.
    const REACH_WAIT: Duration = Duration::from_secs(3);

    /// Whether `url` can be a daemon's relay. One that cannot keeps the
    /// daemon from joining, however long it tries.
    pub fn is_relay_url(url: &str) -> bool {
        url.parse::<RelayUrl>().is_ok()
    }

    pub async fn bind(opts: MeshOpts) -> Result<Self, NetError> {
        Self::bind_with(opts, |builder| builder).await
    }

    pub(crate) async fn bind_with(
        opts: MeshOpts,
        configure: impl FnOnce(Builder) -> Builder,
    ) -> Result<Self, NetError> {
        let relay_url = match &opts.relay_url {
            Some(url) => Some(
                url.parse::<RelayUrl>()
                    .or_raise(|| NetError::RelayUrl(url.clone()))?,
            ),
            None => None,
        };
        let relay_mode = match &relay_url {
            Some(url) => RelayMode::custom([url.clone()]),
            None => RelayMode::Disabled,
        };
        let builder = Endpoint::builder(presets::Minimal)
            .secret_key(opts.identity.0)
            .relay_mode(relay_mode);
        let endpoint = configure(builder)
            .bind()
            .await
            .or_raise(|| NetError::Bind)?;

        let invites = Arc::new(Invites::new(Self::INVITE_LASTS));
        let router = Router::builder(endpoint)
            .accept(
                PairRequest::ALPN,
                PairHandler {
                    invites: Arc::clone(&invites),
                    machines: opts.machines.clone(),
                },
            )
            .accept(
                Self::MACHINE_ALPN,
                Trusted {
                    machines: opts.machines.clone(),
                },
            )
            .spawn();
        Ok(Self {
            inner: Arc::new(Inner {
                router,
                machines: opts.machines,
                invites,
                name: opts.name,
                relay_url,
            }),
        })
    }

    pub fn id(&self) -> MachineId {
        MachineId(self.endpoint().id())
    }

    pub fn machines(&self) -> &Machines {
        &self.inner.machines
    }

    /// Hand out a ticket another machine can pair with, once and for a
    /// while. The ticket handed out before no longer pairs.
    pub async fn invite(&self) -> Result<PairTicket, NetError> {
        if self.inner.relay_url.is_some() {
            tokio::time::timeout(Self::ONLINE_WAIT, self.endpoint().online())
                .await
                .or_raise(|| NetError::Offline)?;
        }
        Ok(PairTicket {
            addr: self.endpoint().addr(),
            secret: self.inner.invites.open(),
        })
    }

    /// Pair with the machine that handed out `ticket` and know it as
    /// `name`. It lets this machine in from then on; this machine does not
    /// let it in, unless it adds this machine in turn.
    ///
    /// The machine is known here before it is asked, so that it is never
    /// asked for what cannot be kept here; that is undone when it refuses,
    /// does not answer, or nobody waits for the answer any longer.
    pub async fn pair(&self, name: &str, ticket: &PairTicket) -> Result<MachineEntry, NetError> {
        let id = ticket.machine();
        if id == self.id() {
            bail!(NetError::OwnTicket);
        }
        let machines = &self.inner.machines;
        let before = machines.find(id);
        let entry = MachineEntry {
            name: name
                .parse::<MachineName>()
                .or_raise(|| NetError::InvalidName(name.to_string()))?,
            id,
            relay_url: ticket.addr.relay_urls().next().map(ToString::to_string),
            outbound: true,
            inbound: before.as_ref().is_some_and(|before| before.inbound),
        };
        machines.add(entry.clone())?;
        let tentative = Tentative {
            machines,
            name,
            before,
            kept: false,
        };

        let request = PairRequest {
            secret: ticket.secret,
            name: self.inner.name.clone(),
            relay_url: self.inner.relay_url.as_ref().map(ToString::to_string),
        };
        let answer = tokio::time::timeout(Self::PAIR_WAIT, self.ask(ticket.addr.clone(), &request))
            .await
            .ok()
            .flatten();
        match answer {
            Some(Ok(())) => {
                tentative.keep();
                Ok(entry)
            }
            Some(Err(refused)) => bail!(NetError::Refused(refused)),
            None => bail!(NetError::Unreachable),
        }
    }

    /// Whether `machine` answers right now and lets this machine in.
    pub async fn reaches(&self, machine: &MachineEntry) -> bool {
        let mut addr = EndpointAddr::new(machine.id.0);
        if let Some(url) = machine.relay_url.as_ref().and_then(|url| url.parse().ok()) {
            addr = addr.with_relay_url(url);
        }
        let asked = async {
            let connection = self
                .endpoint()
                .connect(addr, Self::MACHINE_ALPN)
                .await
                .ok()?;
            let (mut send, mut recv) = connection.open_bi().await.ok()?;
            send.finish().ok()?;
            let answered = recv.read_to_end(0).await.is_ok();
            connection.close(0u32.into(), b"done");
            Some(answered)
        };
        tokio::time::timeout(Self::REACH_WAIT, asked)
            .await
            .ok()
            .flatten()
            .unwrap_or(false)
    }

    /// Leave the mesh: stop answering and let the other machines know.
    pub async fn shutdown(&self) {
        let _ = self.inner.router.shutdown().await;
    }

    fn endpoint(&self) -> &Endpoint {
        self.inner.router.endpoint()
    }

    /// Ask the machine at `addr` to pair. `None` when it gave no answer
    /// that can be read.
    async fn ask(
        &self,
        addr: EndpointAddr,
        request: &PairRequest,
    ) -> Option<std::result::Result<(), PairRefused>> {
        let connection = self
            .endpoint()
            .connect(addr, PairRequest::ALPN)
            .await
            .ok()?;
        let (mut send, mut recv) = connection.open_bi().await.ok()?;
        send.write_all(&request.encode()).await.ok()?;
        send.finish().ok()?;
        let bytes = recv.read_to_end(PairRequest::MESSAGE_LIMIT).await.ok()?;
        connection.close(0u32.into(), b"done");
        PairAnswer::decode(&bytes).ok().map(|answer| answer.0)
    }
}

/// A machine known for as long as it takes to ask it to pair. Unless it
/// is kept, what was known about it before is put back, also when the one
/// asking gives up half way.
struct Tentative<'a> {
    machines: &'a Machines,
    name: &'a str,
    before: Option<MachineEntry>,
    kept: bool,
}

impl Tentative<'_> {
    fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for Tentative<'_> {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        let undone = match self.before.take() {
            Some(before) => self.machines.add(before),
            None => self.machines.remove(self.name).map(drop),
        };
        if let Err(e) = undone {
            tracing::warn!("could not stop trusting a machine that did not pair: {e:?}");
        }
    }
}

/// Lets in the machines that are trusted, and nobody else.
///
/// For now a trusted machine can only ask whether this one is there: every
/// stream it opens is closed again, which is the answer.
#[derive(Debug)]
struct Trusted {
    machines: Machines,
}

impl Trusted {
    /// The machines are kept in a file; looking at it waits.
    async fn trusts(&self, id: MachineId) -> bool {
        let machines = self.machines.clone();
        tokio::task::spawn_blocking(move || machines.allows(id))
            .await
            .unwrap_or(false)
    }
}

impl ProtocolHandler for Trusted {
    async fn accept(&self, connection: Connection) -> std::result::Result<(), AcceptError> {
        let asking = MachineId(connection.remote_id());
        let mut trusted = self.trusts(asking).await;
        while trusted {
            let Ok((mut send, _recv)) = connection.accept_bi().await else {
                return Ok(());
            };
            // Asked again for every stream: a machine may have been removed
            // since it connected.
            trusted = self.trusts(asking).await;
            if trusted {
                send.finish().ok();
            }
        }
        connection.close(403u32.into(), b"not a trusted machine");
        Ok(())
    }
}
