//! Who asks: the proof that a request brings, checked before the request reaches a feature.

use std::pin::Pin;
use std::sync::Arc;

use axum::extract::connect_info::Connected;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, header};
use axum::middleware::Next;
use axum::response::Response;
use axum::serve::IncomingStream;
use komrade_control_api::{Actor, RequestError, Token};

use tokio::net::UnixListener;

use crate::plane::Boxed;
use crate::server::refused;

/// What the control server asks who a token belongs to. The daemon fills it.
pub trait Proofs: Send + Sync + 'static {
    /// Who shows `token`, as they are now.
    ///
    /// # Errors
    ///
    /// [`NotProven`] when the token proves nothing, or when that cannot be found out: it says which. The request then
    /// reaches no feature.
    fn prove(&self, token: Token) -> impl Future<Output = Result<Actor, NotProven>> + Send;

    /// The session whose agent runs `process`, itself or through others. `None` when no agent of this daemon does. It is
    /// asked for a feature that is [for nobody whom an agent runs](crate::MeIs::NoAgent), of who shows no token.
    ///
    /// # Errors
    ///
    /// [`NotProven`] when that cannot be found out, as by one that does not say how. The request then reaches no feature.
    fn who_runs(
        &self,
        _process: u32,
    ) -> impl Future<Output = Result<Option<Actor>, NotProven>> + Send {
        std::future::ready(Err(NotProven::NotKnown {
            reason: "this daemon does not know whom an agent runs".to_owned(),
        }))
    }
}

/// Which process connected, for a server that serves the router of a plane on its own socket:
/// `router.into_make_service_with_connect_info::<Peer>()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peer {
    /// `None` when the system does not say.
    pub(crate) process: Option<u32>,
}

impl Connected<IncomingStream<'_, UnixListener>> for Peer {
    fn connect_info(stream: IncomingStream<'_, UnixListener>) -> Self {
        let peer = stream.io().peer_cred().ok();
        let process = peer.and_then(|it| it.pid());
        Self {
            process: process.and_then(|process| process.try_into().ok()),
        }
    }
}

/// Who asks a feature that is for me and for no agent. Whoever shows no token counts as the session whose agent runs them:
/// an agent can leave its token out, and not whose child it is.
pub(crate) async fn not_run_by_an_agent(
    proofs: &dyn AnyProofs,
    actor: Actor,
    peer: Option<Peer>,
) -> Result<Actor, RequestError> {
    if actor != Actor::Me {
        return Ok(actor);
    }
    let not_proven = |reason: String| RequestError::NotProven { reason };
    let process = peer.and_then(|it| it.process);
    let process = process
        .ok_or_else(|| not_proven("the system does not say which process connected".to_owned()))?;
    let runs = proofs.who_runs(process).await;
    // Whoever asks showed no token that they could leave out next, so both are the same refusal.
    let runs = runs.map_err(|error| match error {
        NotProven::DoesNotHold { reason } | NotProven::NotKnown { reason } => not_proven(reason),
    })?;
    Ok(runs.unwrap_or(Actor::Me))
}

/// Why a token does not say who asks. `reason` never repeats the token: the one who asks reads it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotProven {
    /// It proves nothing. Who shows it may ask again without it, as a command of the CLI does, and then counts as me.
    #[error("the token proves nothing: {reason}")]
    DoesNotHold { reason: String },
    /// Whether it proves something cannot be found out now. Nobody may take that for a token that does not hold: what a
    /// session does would be said to be mine.
    #[error("whether the token proves something is not known: {reason}")]
    NotKnown { reason: String },
}

/// [`Proofs`] of whichever type.
pub(crate) trait AnyProofs: Send + Sync {
    fn prove(
        &self,
        token: Token,
    ) -> Pin<Box<dyn Future<Output = Result<Actor, NotProven>> + Send + '_>>;

    fn who_runs(&self, process: u32) -> Boxed<'_, Result<Option<Actor>, NotProven>>;
}

impl<P: Proofs> AnyProofs for P {
    fn prove(
        &self,
        token: Token,
    ) -> Pin<Box<dyn Future<Output = Result<Actor, NotProven>> + Send + '_>> {
        Box::pin(Proofs::prove(self, token))
    }

    fn who_runs(&self, process: u32) -> Boxed<'_, Result<Option<Actor>, NotProven>> {
        Box::pin(Proofs::who_runs(self, process))
    }
}

/// The proofs of a plane that was handed none: no token holds.
pub(crate) struct NoProofs;

impl Proofs for NoProofs {
    async fn prove(&self, _: Token) -> Result<Actor, NotProven> {
        Err(NotProven::DoesNotHold {
            reason: "this daemon gives out no tokens".to_owned(),
        })
    }
}

/// Hands the request on with its [`Actor`], or refuses it. One without a proof is mine.
pub(crate) async fn check(
    State(proofs): State<Arc<dyn AnyProofs>>,
    mut request: Request,
    next: Next,
) -> Response {
    let actor = match token_of(request.headers()) {
        Ok(None) => Ok(Actor::Me),
        Ok(Some(token)) => proofs.prove(token).await,
        Err(not_proven) => Err(not_proven),
    };
    match actor {
        Ok(actor) => {
            request.extensions_mut().insert(actor);
            next.run(request).await
        }
        Err(NotProven::DoesNotHold { reason }) => refused(&RequestError::NotProven { reason }),
        Err(NotProven::NotKnown { reason }) => refused(&RequestError::NotChecked { reason }),
    }
}

/// The token that `headers` bring. Any other `Authorization` is a proof that does not hold, and not a missing one.
fn token_of(headers: &HeaderMap) -> Result<Option<Token>, NotProven> {
    let mut proofs = headers.get_all(header::AUTHORIZATION).iter();
    let Some(proof) = proofs.next() else {
        return Ok(None);
    };
    let not_proven = |reason: &str| NotProven::DoesNotHold {
        reason: reason.to_owned(),
    };
    if proofs.next().is_some() {
        return Err(not_proven("the request brings several"));
    }
    let token = proof
        .to_str()
        .ok()
        .and_then(|proof| proof.strip_prefix("Bearer "))
        .ok_or_else(|| not_proven("the request brings something else"))?;
    Token::new(token)
        .map(Some)
        .map_err(|error| not_proven(&error.to_string()))
}
