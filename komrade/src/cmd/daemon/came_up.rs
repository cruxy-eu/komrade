//! Whether the daemon that was just installed as a service answers.

use std::path::Path;
use std::time::Duration;

use backon::{ConstantBuilder, Retryable};
use komrade_control_client::SubjectStreamError;
use komrade_daemon::ServiceProcess;
use tokio::net::UnixStream;

use crate::error::CmdError;
use crate::local_daemon::{ControlPlane, SocketArgs, where_its_log_is};

/// How long an installed daemon has until it answers, in looks. It opens its archive first.
const LOOKS: usize = 20;
const LOOKS_EVERY: Duration = Duration::from_millis(500);

/// How long one look waits for an answer: a daemon listens before it answers.
const ANSWERS_WITHIN: Duration = Duration::from_secs(1);

/// What answers where the installed daemon should.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameUp {
    Yes,
    /// Another daemon has its place, so the service ends each time that it is started.
    AnotherAnswers {
        process: u32,
    },
    /// A daemon answers, and the service manager could not be asked whether it is the one of the service.
    SomeoneAnswers {
        process: u32,
    },
    NothingAnswers,
}

impl CameUp {
    /// Looks on `socket` until the process of the service answers, as `service` says it, or until it had its
    /// time.
    pub async fn on(socket: &Path, service: impl Fn() -> ServiceProcess) -> Self {
        let looks = ConstantBuilder::new()
            .with_delay(LOOKS_EVERY)
            .with_max_times(LOOKS);
        let look = async || match answering(socket).await {
            Some(process) => match service() {
                ServiceProcess::Runs(its_own) if its_own == process => Ok(()),
                ServiceProcess::Runs(_) | ServiceProcess::Ended => {
                    Err(Self::AnotherAnswers { process })
                }
                ServiceProcess::NotKnown => Err(Self::SomeoneAnswers { process }),
            },
            None => Err(Self::NothingAnswers),
        };
        match look.retry(looks).await {
            Ok(()) => Self::Yes,
            Err(seen) => seen,
        }
    }

    /// That the installed daemon runs, as far as that is known, or why it does not.
    pub fn said(self, socket: &Path) -> Result<String, CmdError> {
        let socket = socket.display();
        match self {
            Self::Yes => Ok(format!("The daemon runs, and answers on {socket}.")),
            Self::SomeoneAnswers { process } => Ok(format!(
                "A daemon answers on {socket}, the process {process}. Whether it is the one of the service is not known, \
                 because the service manager did not say."
            )),
            Self::AnotherAnswers { process } => Err(CmdError::failed(format!(
                "The service is installed, and does not run: another daemon, the process {process}, answers on {socket}. \
                 Once you stop that one, the service starts by itself within seconds"
            ))),
            Self::NothingAnswers => Err(CmdError::failed(format!(
                "The service is installed, and nothing answers on {socket} yet. It may still bring a large archive to its \
                 version. If it does not come up, {} why",
                where_its_log_is()
            ))),
        }
    }
}

/// The process of the daemon that answers on `socket`.
async fn answering(socket: &Path) -> Option<u32> {
    let args = SocketArgs {
        socket: Some(socket.to_owned()),
    };
    let daemon = ControlPlane::at(args).ok()?;
    let opened = tokio::time::timeout(ANSWERS_WITHIN, daemon.fleet().follow_health()).await;
    if let Err(SubjectStreamError::Unreachable) = opened.ok()? {
        return None;
    }
    let peer = UnixStream::connect(socket).await.ok()?.peer_cred().ok()?;
    u32::try_from(peer.pid()?).ok()
}

#[cfg(test)]
mod tests {
    use tokio::net::UnixListener;

    use super::*;
    use crate::local_daemon::fake::{FakeDaemon, session_in};

    #[tokio::test]
    async fn an_installed_daemon_came_up_only_when_its_own_process_answers() {
        let daemon = FakeDaemon::start(session_in(komrade_sessions_client::Place::Free), [], []);
        let socket = daemon.socket().socket.unwrap();
        let own = std::process::id();

        let runs = CameUp::on(&socket, || ServiceProcess::Runs(own)).await;
        assert_eq!(runs, CameUp::Yes);
        tokio::time::pause();
        for service in [ServiceProcess::Ended, ServiceProcess::Runs(own + 1)] {
            let another = CameUp::on(&socket, || service).await;
            assert_eq!(another, CameUp::AnotherAnswers { process: own });
        }
        let someone = CameUp::on(&socket, || ServiceProcess::NotKnown).await;
        assert_eq!(someone, CameUp::SomeoneAnswers { process: own });
        let said = someone.said(&socket).unwrap();
        assert!(said.contains("not known"), "{said}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_daemon_that_ends_or_only_listens_did_not_come_up() {
        let dir = tempfile::tempdir().unwrap();
        let (gone, silent) = (dir.path().join("gone.sock"), dir.path().join("silent.sock"));
        let _listens = UnixListener::bind(&silent).unwrap();

        for socket in [gone, silent] {
            let seen = CameUp::on(&socket, || ServiceProcess::Runs(std::process::id())).await;
            assert_eq!(seen, CameUp::NothingAnswers, "{}", socket.display());
            let said = seen.said(&socket).unwrap_err().to_string();
            assert!(said.contains("nothing answers on"), "{said}");
        }
    }
}
