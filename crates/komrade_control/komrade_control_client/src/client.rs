//! The client: it sends operations and follows live streams, over the daemon's Unix socket.

use exn::{Exn, ResultExt};
use komrade_control_api::{Feature, Operation, Subject};
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite;

use crate::exchange::{self, JSON, NOT_SERVED, StreamEnd};
use crate::{
    ControlClientConfiguration, ControlClientError, LiveStream, SendError, StreamError,
    SubjectStream, SubjectStreamError,
};

/// A client of the control plane of one daemon: it sends operations to any feature, and follows the live streams of
/// features and of their subjects.
///
/// A clone shares the connections of the client, so every part of a program can hold one.
#[derive(Debug, Clone)]
pub struct ControlClient {
    configuration: ControlClientConfiguration,
    http: reqwest::Client,
}

impl ControlClient {
    /// A client of the daemon that `configuration` names. It connects when it first sends.
    ///
    /// # Errors
    ///
    /// [`ControlClientError::Unavailable`] when the system cannot make a client of HTTP.
    pub fn new(configuration: ControlClientConfiguration) -> exn::Result<Self, ControlClientError> {
        let http = reqwest::Client::builder()
            .unix_socket(configuration.socket.clone())
            .build()
            .or_raise(|| ControlClientError::Unavailable)?;
        Ok(Self {
            configuration,
            http,
        })
    }

    pub fn configuration(&self) -> &ControlClientConfiguration {
        &self.configuration
    }

    /// Sends `operation` to its feature, and returns what the daemon answered: the answer of the operation, or its
    /// error.
    ///
    /// The error of the operation is the daemon's answer, so it arrives as itself, and the caller decides on it.
    ///
    /// # Errors
    ///
    /// [`SendError::Unreachable`] when no answer came within the
    /// [request timeout](ControlClientConfiguration::request_timeout),
    /// [`SendError::NotServed`] when the daemon does not serve the operation yet,
    /// [`SendError::NotRead`] when it could not read the request,
    /// and [`SendError::Unreadable`] when the answer is no answer of the operation.
    pub async fn send<O: Operation>(
        &self,
        operation: O,
    ) -> exn::Result<Result<O::Answer, O::Error>, SendError> {
        let feature = <O::Feature as Feature>::NAME;
        let exchange = async {
            let response = self
                .http
                .post(exchange::operations_url(feature))
                .header(reqwest::header::CONTENT_TYPE, JSON)
                .body(exchange::request_body(&operation))
                .send()
                .await
                .or_raise(|| SendError::Unreachable)?;
            let status = response.status().as_u16();
            let body = response.text().await.or_raise(|| SendError::Unreachable)?;
            Ok::<_, Exn<SendError>>((status, body))
        };
        let (status, body) = tokio::time::timeout(self.configuration.request_timeout, exchange)
            .await
            .or_raise(|| SendError::Unreachable)??;
        exchange::read_reply::<O>(status, &body)
    }

    /// Opens the live stream of the feature `F`, and returns once the daemon took it.
    ///
    /// The [snapshot](komrade_control_api::StreamMessage::Snapshot) is the first message that the stream
    /// [hands over](LiveStream::next), and every change comes after it.
    ///
    /// # Errors
    ///
    /// [`StreamError::Unreachable`] when the daemon did not take the stream within the
    /// [request timeout](ControlClientConfiguration::request_timeout),
    /// [`StreamError::NotServed`] when it does not mount the feature,
    /// and [`StreamError::Unreadable`] when something else than a control plane answered.
    pub async fn follow<F: Feature>(&self) -> exn::Result<LiveStream<F>, StreamError> {
        let not_served = StreamError::NotServed { feature: F::NAME };
        let socket = self.open(exchange::stream_url(F::NAME), not_served).await?;
        Ok(LiveStream::new(socket, self.configuration.silence_limit))
    }

    /// Opens the stream of the subject of the kind `S` that `name` names, and returns once the daemon took it.
    ///
    /// Following is how a client says that it looks at the subject: the feature works on it for as long as the
    /// stream is open. The [snapshot](komrade_control_api::StreamMessage::Snapshot) is the first message that the
    /// stream [hands over](SubjectStream::next), unless the feature does not know the subject: the stream then ends
    /// with [`SubjectStreamError::NotKnown`] instead.
    ///
    /// # Errors
    ///
    /// [`SubjectStreamError::Unreachable`] when the daemon did not take the stream within the
    /// [request timeout](ControlClientConfiguration::request_timeout),
    /// [`SubjectStreamError::NotServed`] when it serves no stream for that kind of subject,
    /// and [`SubjectStreamError::Unreadable`] when it could not read the name, or something else than a control
    /// plane answered.
    pub async fn follow_subject<S: Subject>(
        &self,
        name: &S::Name,
    ) -> exn::Result<SubjectStream<S>, SubjectStreamError> {
        let not_served = SubjectStreamError::NotServed {
            feature: <S::Feature as Feature>::NAME,
            kind: S::KIND,
        };
        let socket = self
            .open(exchange::subject_stream_url::<S>(name), not_served)
            .await?;
        Ok(SubjectStream::new(socket, self.configuration.silence_limit))
    }

    /// Opens the WebSocket at `url`. A daemon that does not serve it refuses with `not_served`.
    async fn open<E: StreamEnd>(
        &self,
        url: String,
        not_served: E,
    ) -> exn::Result<WebSocketStream<UnixStream>, E> {
        let opening = async {
            let connection = UnixStream::connect(&self.configuration.socket)
                .await
                .or_raise(E::unreachable)?;
            let (socket, _) = tokio_tungstenite::client_async(url, connection)
                .await
                .map_err(|error| refused(error, not_served))?;
            Ok(socket)
        };
        tokio::time::timeout(self.configuration.request_timeout, opening)
            .await
            .or_raise(E::unreachable)?
    }
}

/// Why the daemon did not take a live stream. One that it does not serve is `not_served`.
fn refused<E: StreamEnd>(error: tungstenite::Error, not_served: E) -> Exn<E> {
    let refusal = match &error {
        tungstenite::Error::Http(response) if response.status().as_u16() == NOT_SERVED => {
            not_served
        }
        tungstenite::Error::Http(_) => E::unreadable(),
        _ => E::unreachable(),
    };
    Exn::new(error).raise(refusal)
}
