//! The client: it sends operations and follows live streams, over the daemon's Unix socket.

use exn::{Exn, ResultExt};
use komrade_control_api::{ByteSubject, Feature, Operation, StreamMessage, Subject};
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::bytes;
use crate::exchange::{self, JSON, NOT_ALLOWED, NOT_PROVEN, NOT_SERVED, StreamEnd, UNAVAILABLE};
use crate::{
    ByteReader, ByteWriter, ControlClientConfiguration, ControlClientError, LiveStream, SendError,
    StreamError, SubjectStream, SubjectStreamError,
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
    /// [`SendError::Unreachable`] when no daemon listens, [`SendError::Unanswered`] when no answer came within the
    /// [request timeout](ControlClientConfiguration::request_timeout),
    /// [`SendError::NotServed`] when the daemon does not serve the operation yet,
    /// [`SendError::NotRead`] when it could not read the request,
    /// [`SendError::NotProven`] when the [token](ControlClientConfiguration::token) does not hold,
    /// and [`SendError::Unreadable`] when the answer is no answer of the operation.
    pub async fn send<O: Operation>(
        &self,
        operation: O,
    ) -> exn::Result<Result<O::Answer, O::Error>, SendError> {
        let feature = <O::Feature as Feature>::NAME;
        let unanswered = || SendError::Unanswered {
            feature,
            operation: O::NAME,
        };
        let exchange = async {
            let mut request = self
                .http
                .post(exchange::operations_url(feature))
                .header(reqwest::header::CONTENT_TYPE, JSON);
            if let Some(token) = &self.configuration.token {
                request = request.bearer_auth(token.reveal());
            }
            let response = request
                .body(exchange::request_body(&operation))
                .send()
                .await
                .map_err(|error| {
                    let why = if error.is_connect() {
                        SendError::Unreachable
                    } else {
                        unanswered()
                    };
                    Exn::new(error).raise(why)
                })?;
            let status = response.status().as_u16();
            let body = response.text().await.or_raise(unanswered)?;
            Ok::<_, Exn<SendError>>((status, body))
        };
        let (status, body) = tokio::time::timeout(self.configuration.request_timeout, exchange)
            .await
            .or_raise(unanswered)??;
        exchange::read_reply::<O>(status, &body)
    }

    /// Opens the live stream of the feature `F`, and returns once the daemon took it.
    ///
    /// The [snapshot](komrade_control_api::StreamMessage::Snapshot) is the first message that the stream
    /// [hands over](LiveStream::next), and every change comes after it.
    ///
    /// # Errors
    ///
    /// [`StreamError::Unreachable`] when no daemon listens,
    /// [`StreamError::Unanswered`] when it did not take the stream within the
    /// [request timeout](ControlClientConfiguration::request_timeout),
    /// [`StreamError::NotServed`] when it does not mount the feature,
    /// [`StreamError::NotAllowed`] when its live state is not for whoever the client asks as,
    /// and [`StreamError::Unreadable`] when something else than a control plane answered.
    pub async fn follow<F: Feature>(&self) -> exn::Result<LiveStream<F>, StreamError> {
        let not_served = StreamError::NotServed { feature: F::NAME };
        let socket = self.open(exchange::stream_url(F::NAME), not_served).await?;
        Ok(LiveStream::new(socket, self.configuration.silence_limit))
    }

    /// The live state of the feature `F` as it is now: the snapshot that its stream starts with, after which the stream
    /// is closed.
    ///
    /// # Errors
    ///
    /// As [`follow`](Self::follow) says, [`StreamError::Unanswered`] when the snapshot did not come within the
    /// [request timeout](ControlClientConfiguration::request_timeout) either,
    /// and [`StreamError::Unreadable`] when the stream starts with something else than a snapshot that the client reads.
    pub async fn snapshot<F: Feature>(&self) -> exn::Result<F::State, StreamError> {
        let limit = self.configuration.request_timeout;
        let mut stream = self.follow::<F>().await?;
        let first = tokio::time::timeout(limit, stream.next())
            .await
            .or_raise(|| StreamError::Unanswered)?;
        // The daemon hears that nobody follows any more. One that does not say goodbye is left without.
        let _ = tokio::time::timeout(limit, stream.close()).await;
        match first? {
            StreamMessage::Snapshot(snapshot) => Ok(snapshot.state),
            _ => Err(Exn::new(StreamError::Unreadable)),
        }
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

    /// Attaches to the bytes of the subject of the kind `S` that `name` names, which the client looks at as `view` says,
    /// and returns once the daemon took the stream.
    ///
    /// The two halves are used at once: what the subject writes comes from the [reader](ByteReader::next), and what the
    /// client writes goes to the [writer](ByteWriter::write). Every client has an attach of its own.
    /// A subject that the feature does not know ends the stream: the reader says so with
    /// [`SubjectStreamError::NotKnown`].
    ///
    /// # Errors
    ///
    /// As [`follow_subject`](Self::follow_subject) says.
    pub async fn follow_bytes<S: ByteSubject>(
        &self,
        name: &S::Name,
        view: &S::View,
    ) -> exn::Result<(ByteReader<S>, ByteWriter<S>), SubjectStreamError> {
        let not_served = SubjectStreamError::NotServed {
            feature: <S::Feature as Feature>::NAME,
            kind: S::KIND,
        };
        let socket = self
            .open(exchange::subject_bytes_url::<S>(name), not_served)
            .await?;
        let (reader, mut writer) = bytes::halves(socket, &self.configuration);
        // A daemon that closed the stream already takes no view, and the reader says why it closed.
        let _ = writer.change_view(view).await;
        Ok((reader, writer))
    }

    /// Opens the WebSocket at `url`. A daemon that does not serve it refuses with `not_served`.
    async fn open<E: StreamEnd>(
        &self,
        url: String,
        not_served: E,
    ) -> exn::Result<WebSocketStream<UnixStream>, E> {
        let mut request = url.into_client_request().or_raise(E::unreadable)?;
        if let Some(token) = &self.configuration.token {
            let mut proof = HeaderValue::from_str(&format!("Bearer {}", token.reveal()))
                .or_raise(E::not_proven)?;
            proof.set_sensitive(true);
            request.headers_mut().insert(AUTHORIZATION, proof);
        }
        let opening = async {
            let connection = UnixStream::connect(&self.configuration.socket)
                .await
                .or_raise(E::unreachable)?;
            let largest = Some(self.configuration.largest_message);
            // The daemon sends each message as one frame.
            let limits = WebSocketConfig::default()
                .max_message_size(largest)
                .max_frame_size(largest);
            let opened =
                tokio_tungstenite::client_async_with_config(request, connection, Some(limits));
            let (socket, _) = opened.await.map_err(|error| refused(error, not_served))?;
            Ok(socket)
        };
        tokio::time::timeout(self.configuration.request_timeout, opening)
            .await
            .or_raise(E::unanswered)?
    }
}

/// Why the daemon did not take a live stream. One that it does not serve is `not_served`.
fn refused<E: StreamEnd>(error: tungstenite::Error, not_served: E) -> Exn<E> {
    let refusal = match &error {
        tungstenite::Error::Http(response) if response.status().as_u16() == NOT_SERVED => {
            not_served
        }
        tungstenite::Error::Http(response) if response.status().as_u16() == NOT_PROVEN => {
            E::not_proven()
        }
        tungstenite::Error::Http(response) if response.status().as_u16() == NOT_ALLOWED => {
            E::not_allowed()
        }
        // It may open the next time.
        tungstenite::Error::Http(response) if response.status().as_u16() == UNAVAILABLE => {
            E::unanswered()
        }
        tungstenite::Error::Http(_) => E::unreadable(),
        _ => E::unanswered(),
    };
    Exn::new(error).raise(refusal)
}
