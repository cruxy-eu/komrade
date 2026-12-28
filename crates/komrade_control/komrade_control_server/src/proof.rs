//! Who asks: the proof that a request brings, checked before the request reaches a feature.

use std::pin::Pin;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, header};
use axum::middleware::Next;
use axum::response::Response;
use komrade_control_api::{Actor, RequestError, Token};

use crate::server::refused;

/// What the control server asks who a token belongs to. The daemon fills it.
pub trait Proofs: Send + Sync + 'static {
    /// Who shows `token`, as they are now.
    ///
    /// # Errors
    ///
    /// [`NotProven`] when the token proves nothing, or when that cannot be found out. The request then reaches no
    /// feature.
    fn prove(&self, token: Token) -> impl Future<Output = Result<Actor, NotProven>> + Send;
}

/// Why a token does not say who asks. `reason` never repeats the token: the one who asks reads it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the token proves nothing: {reason}")]
pub struct NotProven {
    pub reason: String,
}

/// [`Proofs`] of whichever type.
pub(crate) trait AnyProofs: Send + Sync {
    fn prove(
        &self,
        token: Token,
    ) -> Pin<Box<dyn Future<Output = Result<Actor, NotProven>> + Send + '_>>;
}

impl<P: Proofs> AnyProofs for P {
    fn prove(
        &self,
        token: Token,
    ) -> Pin<Box<dyn Future<Output = Result<Actor, NotProven>> + Send + '_>> {
        Box::pin(Proofs::prove(self, token))
    }
}

/// The proofs of a plane that was handed none: no token holds.
pub(crate) struct NoProofs;

impl Proofs for NoProofs {
    async fn prove(&self, _: Token) -> Result<Actor, NotProven> {
        Err(NotProven {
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
        Err(NotProven { reason }) => refused(&RequestError::NotProven { reason }),
    }
}

/// The token that `headers` bring. Any other `Authorization` is a proof that does not hold, and not a missing one.
fn token_of(headers: &HeaderMap) -> Result<Option<Token>, NotProven> {
    let mut proofs = headers.get_all(header::AUTHORIZATION).iter();
    let Some(proof) = proofs.next() else {
        return Ok(None);
    };
    let not_proven = |reason: &str| NotProven {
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
