//! The live states of the daemon, followed for the picker for as long as it is open.

use std::future::Future;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_control_api::{Feature, StreamMessage};
use komrade_control_client::{LiveStream, StreamError, SubjectStreamError};
use komrade_picker::{Followed, Input};
use komrade_workspaces_client::BuildDirectoriesIn;
use tokio::task::JoinSet;

use crate::local_daemon::ControlPlane;

/// The longest that the picker waits before it tries the daemon again.
const RETRY_AT_MOST: Duration = Duration::from_secs(5);

/// How long the daemon may take to say something of a live state before the picker says that it does not. It goes on
/// waiting all the same: a daemon that is slow has its say.
const SAID_WITHIN: Duration = Duration::from_secs(2);

/// How long after that it is asked anew.
const GIVEN_UP_AFTER: Duration = Duration::from_secs(30);

/// The streams that are followed. They end when it is let go.
pub struct Following {
    daemon: Arc<ControlPlane>,
    inputs: Sender<Input>,
    tasks: JoinSet<()>,
}

impl Following {
    /// Follows the projects, the worktrees, the sessions and the inbox, and sends what they say to `inputs`.
    pub fn start(daemon: Arc<ControlPlane>, inputs: Sender<Input>) -> Self {
        let mut tasks = JoinSet::new();
        let (fleet, workspaces) = (daemon.fleet(), daemon.workspaces());
        let (sessions, review) = (daemon.sessions(), daemon.review());

        let to = |what| Said {
            daemon: Arc::clone(&daemon),
            inputs: inputs.clone(),
            what,
        };
        tasks.spawn(follow(to(Followed::Fleet), Input::Fleet, move || {
            let fleet = fleet.clone();
            async move { fleet.follow().await }
        }));
        tasks.spawn(follow(to(Followed::Tree), Input::Tree, move || {
            let workspaces = workspaces.clone();
            async move { workspaces.follow().await }
        }));
        tasks.spawn(follow(to(Followed::Sessions), Input::Sessions, move || {
            let sessions = sessions.clone();
            async move { sessions.follow().await.map_err(|error| (*error).clone()) }
        }));
        tasks.spawn(follow(to(Followed::Inbox), Input::Inbox, move || {
            let review = review.clone();
            async move { review.follow().await.map_err(|error| (*error).clone()) }
        }));
        Self {
            daemon,
            inputs,
            tasks,
        }
    }

    /// Follows what the build directories `of` take.
    pub fn measure(&mut self, of: BuildDirectoriesIn) {
        let workspaces = self.daemon.workspaces();
        let inputs = self.inputs.clone();
        self.tasks.spawn(async move {
            loop {
                let opened = (|| async {
                    let mut stream = workspaces.follow_build_directories(&of).await?;
                    let first = stream.next().await.map_err(|error| (*error).clone())?;
                    Ok((stream, first))
                })
                .retry(waits())
                .when(|error| !is_never_served(error))
                .await;
                let Ok((mut stream, first)) = opened else {
                    return;
                };
                let mut message = first;
                loop {
                    let input = Input::BuildDirectories {
                        of: of.clone(),
                        message,
                    };
                    if inputs.send(input).is_err() {
                        return;
                    }
                    message = match stream.next().await {
                        Ok(next) => next,
                        Err(error) if is_never_served(&error) => return,
                        Err(_) => break,
                    };
                }
            }
        });
    }
}

/// Whether asking again brings the same: the project was removed, or the daemon does not serve sizes.
fn is_never_served(error: &SubjectStreamError) -> bool {
    matches!(
        error,
        SubjectStreamError::NotKnown | SubjectStreamError::NotServed { .. }
    )
}

fn waits() -> ExponentialBuilder {
    ExponentialBuilder::default()
        .with_min_delay(Duration::from_millis(500))
        .with_max_delay(RETRY_AT_MOST)
        .without_max_times()
}

/// Where what a live state says goes.
struct Said {
    daemon: Arc<ControlPlane>,
    inputs: Sender<Input>,
    what: Followed,
}

impl Said {
    fn refused(&self, error: &StreamError) {
        let input = Input::NotFollowed {
            what: self.what,
            reason: self.daemon.unread(error).to_string(),
        };
        // A picker that is gone needs no input.
        let _ = self.inputs.send(input);
    }
}

/// Hands on everything that a live state says, and opens it again when it ends, until the picker is gone.
async fn follow<F, Opening>(
    said: Said,
    input: fn(StreamMessage<F::State, F::Change>) -> Input,
    open: impl Fn() -> Opening,
) where
    F: Feature,
    Opening: Future<Output = Result<LiveStream<F>, StreamError>>,
{
    loop {
        // A daemon that takes the stream and says nothing has not opened it.
        let opened = (|| async {
            let opening = async {
                let mut stream = open().await?;
                let first = stream.next().await.map_err(|error| (*error).clone())?;
                Ok((stream, first))
            };
            tokio::pin!(opening);
            if let Ok(opened) = tokio::time::timeout(SAID_WITHIN, &mut opening).await {
                return opened;
            }
            said.refused(&StreamError::Unanswered);
            let opened = tokio::time::timeout(GIVEN_UP_AFTER, opening).await;
            opened.unwrap_or(Err(StreamError::Unanswered))
        })
        .retry(waits())
        .notify(|error: &StreamError, _| said.refused(error))
        .await;
        let Ok((mut stream, mut message)) = opened else {
            return;
        };
        loop {
            if said.inputs.send(input(message)).is_err() {
                return;
            }
            message = match stream.next().await {
                Ok(next) => next,
                Err(error) => {
                    said.refused(&error);
                    break;
                }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Instant;

    use komrade_picker::{Effect, Picker, PickerConfiguration, RunsIn};
    use komrade_sessions_client::Place;

    use super::*;
    use crate::local_daemon::fake::{FakeDaemon, session_in};
    use crate::local_daemon::tests::at;

    const LIMIT: Duration = Duration::from_secs(10);

    /// Hands what comes in to a picker until what it answers `key` with `is_the_answer`.
    async fn until_it_answers(
        inputs: &Receiver<Input>,
        key: komrade_picker::Key,
        is_the_answer: impl Fn(&[Effect]) -> bool,
    ) -> Vec<Effect> {
        let mut picker = Picker::new(PickerConfiguration {
            current_worktree: None,
            home: None,
            recent: Vec::new(),
            recent_count: 0,
            new_session_in: None,
            runs_in: RunsIn::Command,
        });
        let started = Instant::now();
        let mut last = Vec::new();
        while started.elapsed() < LIMIT {
            while let Ok(input) = inputs.try_recv() {
                picker.handle(input);
            }
            let effects = picker.handle(Input::Key(key));
            if is_the_answer(&effects) {
                return effects;
            }
            last = effects;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the picker does not answer so in {LIMIT:?}, and last with {last:?}");
    }

    #[tokio::test]
    async fn a_daemon_that_does_not_serve_everything_still_has_its_sessions_listed() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let plane = Arc::new(daemon.plane.clone());
        let (sender, inputs) = channel();
        let _following = Following::start(plane, sender);

        // On a machine that stands still it says first that no daemon answers.
        let opens_it = |effects: &[Effect]| {
            matches!(
                effects,
                [Effect::Close(komrade_picker::Choice::Open(session))] if session.name == "login"
            )
        };
        until_it_answers(&inputs, komrade_picker::Key::Enter, opens_it).await;
    }

    #[tokio::test]
    async fn a_daemon_that_hangs_is_said_to_within_seconds() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("daemon.sock");
        // It takes every connection, and answers none.
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let hanging = tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok(connection) = listener.accept().await {
                held.push(connection);
            }
        });
        let plane = Arc::new(ControlPlane::at(at(&socket)).unwrap());
        let (sender, inputs) = channel();
        let _following = Following::start(plane, sender);

        let effects =
            until_it_answers(&inputs, komrade_picker::Key::Other, |it| !it.is_empty()).await;

        let [Effect::Close(komrade_picker::Choice::NoDaemon { reason })] = &effects[..] else {
            panic!("the daemon answers: {effects:?}");
        };
        assert!(reason.contains("does not answer"), "{reason}");
        hanging.abort();
    }

    #[tokio::test]
    async fn without_a_daemon_the_picker_says_where_none_listens() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("daemon.sock");
        let plane = Arc::new(ControlPlane::at(at(&socket)).unwrap());
        let (sender, inputs) = channel();
        let _following = Following::start(plane, sender);

        let effects =
            until_it_answers(&inputs, komrade_picker::Key::Other, |it| !it.is_empty()).await;

        let [Effect::Close(komrade_picker::Choice::NoDaemon { reason })] = &effects[..] else {
            panic!("there is a daemon: {effects:?}");
        };
        assert!(reason.contains("daemon.sock"), "{reason}");
    }
}
