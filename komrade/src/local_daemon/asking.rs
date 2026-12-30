//! As whom a command asks the daemon.
//!
//! Nobody states their own address. A session shows its token, and whoever shows none is the user of the machine. So a
//! command that an agent runs without a token, and that would speak in my name, is caught here.

use std::ffi::OsString;

use komrade_agents::AgentCli;
use komrade_agents::environment::{SESSION, TOKEN};
use komrade_control_client::SendError;
use komrade_machine::prelude::*;
use komrade_sessions_client::{SessionId, TakeSessionTokenError, Token};

use crate::error::CmdError;
use crate::local_daemon::{ControlPlane, SocketArgs};

/// As whom a command asks, by the environment that it runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    /// As the session whose token this is.
    WithToken(Token),
    /// As this session, whose token the daemon gives: its agent started without one, or keeps from its commands what
    /// looks like a secret.
    AsSession(SessionId),
    /// As the user of the machine.
    Me,
}

impl Asks {
    pub fn from_env() -> Result<Self, CmdError> {
        Self::among(|name| std::env::var_os(name))
    }

    /// By the `variable`s, each by its name.
    fn among(variable: impl Fn(&str) -> Option<OsString>) -> Result<Self, CmdError> {
        // One that cannot be read is no missing one: that would be me.
        if let Some(token) = variable(TOKEN) {
            let token = token.into_string().ok().and_then(|it| Token::new(it).ok());
            return token.map(Self::WithToken).ok_or_raise(|| {
                CmdError::failed(format!(
                    "`{TOKEN}` holds no token, so komrade does not know who asks"
                ))
            });
        }
        if let Some(session) = variable(SESSION) {
            let session = session.into_string().ok();
            return session
                .map(|it| Self::AsSession(it.as_str().into()))
                .ok_or_raise(|| {
                    CmdError::failed(format!(
                        "`{SESSION}` holds no session, so komrade does not know who asks"
                    ))
                });
        }
        let cli = AgentCli::Claude;
        if variable(cli.shell_variable()).is_some() {
            let name = cli.name();
            bail!(CmdError::failed(format!(
                "An agent runs this command, and komrade does not know its session, so it has no address. Start the \
                 agent in a workspace with `komrade agent {name}`; `komrade agent {name} -- --resume` goes on with a \
                 conversation."
            )));
        }
        Ok(Self::Me)
    }
}

/// That a command of an agent did not reach the `daemon`, in words: it may run where the agent CLI lets nothing out.
pub fn not_reached_by_an_agent(daemon: &ControlPlane) -> CmdError {
    CmdError::failed(format!(
        "The daemon could not be reached. In a sandbox the socket {} has to be allowed. Outside of one, no daemon runs.",
        daemon.socket().display()
    ))
}

/// Why a session has no token to show.
enum NoToken {
    /// The daemon knows no such session.
    Refused(CmdError),
    /// No daemon said whether there is one.
    NotKnown(CmdError),
}

/// The token of `session`, from the daemon.
async fn token_of(
    daemon: &ControlPlane,
    session: SessionId,
) -> std::result::Result<Token, NoToken> {
    let taken = daemon.sessions().take_session_token(session).await;
    let taken = taken.map_err(|error| {
        NoToken::NotKnown(match &*error {
            SendError::Unreachable => not_reached_by_an_agent(daemon),
            error => daemon.unread_answer(error),
        })
    })?;
    let taken = taken.map_err(|refused| {
        let why = CmdError::failed(format!("komrade does not know who asks: {refused}"));
        match refused {
            TakeSessionTokenError::UnknownSession => NoToken::Refused(why),
            TakeSessionTokenError::NotGiven { .. } => NoToken::NotKnown(why),
        }
    })?;
    Ok(taken.token)
}

/// The daemon, asked as `asks`.
pub async fn as_who_asks(args: SocketArgs, asks: Asks) -> Result<ControlPlane, CmdError> {
    let token = match asks {
        Asks::Me => return ControlPlane::at(args),
        Asks::WithToken(token) => token,
        Asks::AsSession(session) => {
            match token_of(&ControlPlane::at(args.clone())?, session).await {
                Ok(token) => token,
                Err(NoToken::Refused(why) | NoToken::NotKnown(why)) => bail!(why),
            }
        }
    };
    ControlPlane::showing(args, token)
}

/// The daemon, asked as the session that runs this command, and as me where nothing proves a session.
///
/// That is my own shell, and also an agent that komrade did not start or whose session has ended: it may do here what I
/// may. A command that speaks for whoever runs it refuses such an agent, with [`Asks::from_env`] and [`as_who_asks`].
///
/// Only a daemon that refuses the proof makes it me. One that does not say whether it holds stops the command: what the
/// session does would be said to be mine. A hook goes another way, in [`Reports`](crate::cmd::agent::report::Reports):
/// what it tells is said of its session and of nobody who asks, and an agent never waits for it, so it goes out without
/// a proof for either reason.
pub async fn as_proven(args: SocketArgs) -> Result<ControlPlane, CmdError> {
    proven(args, Asks::from_env().unwrap_or(Asks::Me)).await
}

async fn proven(args: SocketArgs, asks: Asks) -> Result<ControlPlane, CmdError> {
    let token = match asks {
        Asks::Me => return ControlPlane::at(args),
        Asks::WithToken(token) => token,
        Asks::AsSession(session) => {
            match token_of(&ControlPlane::at(args.clone())?, session).await {
                Ok(token) => token,
                Err(NoToken::Refused(_)) => return ControlPlane::at(args),
                Err(NoToken::NotKnown(why)) => bail!(why),
            }
        }
    };
    let daemon = ControlPlane::showing(args.clone(), token)?;
    // The daemon refuses whatever comes with a token that does not hold, so it is looked at before the command asks.
    match daemon.sessions().who_am_i().await {
        Err(error) if matches!(&*error, SendError::NotProven { .. }) => ControlPlane::at(args),
        Err(error)
            if matches!(
                &*error,
                SendError::Unanswered { .. } | SendError::Unavailable { .. }
            ) =>
        {
            bail!(daemon.unread_answer(&error))
        }
        // The command shows the token all the same, and says itself what is wrong with the daemon.
        Ok(_) | Err(_) => Ok(daemon),
    }
}

#[cfg(test)]
mod tests {
    use komrade_control_api::Actor;
    use komrade_sessions_client::Place;

    use super::*;
    use crate::local_daemon::fake::{
        FakeDaemon, TOKEN_NOT_CHECKED, TOKEN_OF_THE_SESSION, session_in,
    };
    use crate::local_daemon::tests::{at, soon};

    fn among(variables: &[(&str, &str)]) -> Result<Asks, CmdError> {
        Asks::among(|name| {
            let found = variables.iter().find(|(named, _)| *named == name);
            found.map(|(_, value)| value.into())
        })
    }

    #[test]
    fn a_command_asks_as_the_session_that_its_environment_names_and_else_as_me() {
        let token = || Token::new("a1b2c3d4.5f0c").unwrap();

        let both = among(&[(TOKEN, "a1b2c3d4.5f0c"), (SESSION, "a1b2c3d4")]);
        assert_eq!(both.unwrap(), Asks::WithToken(token()));
        let without = among(&[(SESSION, "a1b2c3d4"), ("CLAUDECODE", "1")]);
        assert_eq!(without.unwrap(), Asks::AsSession("a1b2c3d4".into()));
        assert_eq!(among(&[]).unwrap(), Asks::Me);
    }

    #[test]
    fn an_agent_that_komrade_did_not_start_and_a_token_that_is_none_are_not_me() {
        let by_hand = among(&[("CLAUDECODE", "1")]).unwrap_err().to_string();
        assert!(by_hand.contains("komrade agent claude"), "{by_hand}");

        for token in ["", "two words"] {
            let refused = among(&[(TOKEN, token), (SESSION, "a1b2c3d4")]);
            let said = refused.unwrap_err().to_string();
            assert!(said.contains("does not know who asks"), "{said}");
        }
    }

    #[tokio::test]
    async fn a_command_asks_as_its_session_when_that_is_proven_and_else_as_me() {
        let place = Place::Workspace {
            workspace: "kp/main".parse().unwrap(),
        };
        let daemon = FakeDaemon::start(session_in(place), [], []);
        let asked_as = async |asks| {
            let plane = soon(proven(daemon.socket(), asks)).await.unwrap();
            soon(plane.sessions().who_am_i()).await.unwrap().unwrap()
        };
        let with = |token| Asks::WithToken(Token::new(token).unwrap());

        for proof in [
            with(TOKEN_OF_THE_SESSION),
            Asks::AsSession("a1b2c3d4".into()),
        ] {
            let actor = asked_as(proof).await;
            assert!(matches!(actor, Actor::Session { .. }), "{actor:?}");
        }
        for none in [with("a1b2c3d4.of-another-daemon"), Asks::Me] {
            assert_eq!(asked_as(none).await, Actor::Me);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_of_a_session_stops_at_a_daemon_that_is_silent_and_is_not_me() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("hangs.sock");
        // It connects, and nobody ever answers.
        let _hangs = std::os::unix::net::UnixListener::bind(&socket).unwrap();

        for asks in [
            Asks::WithToken(Token::new(TOKEN_OF_THE_SESSION).unwrap()),
            Asks::AsSession("a1b2c3d4".into()),
        ] {
            let stopped = proven(at(&socket), asks).await.map(|_| ());
            let said = stopped.unwrap_err().to_string();
            assert!(said.contains("does not answer"), "{said}");
        }
    }

    #[tokio::test]
    async fn a_command_stops_when_the_daemon_cannot_find_out_whether_its_token_holds() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let asks = Asks::WithToken(Token::new(TOKEN_NOT_CHECKED).unwrap());

        let stopped = soon(proven(daemon.socket(), asks)).await.map(|_| ());

        let said = stopped.unwrap_err().to_string();
        assert!(said.contains("not its sessions"), "{said}");
    }

    #[tokio::test]
    async fn a_command_of_a_session_is_never_me_because_no_daemon_ran() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");

        // It asks with its token, also a daemon that starts in between.
        let with = Asks::WithToken(Token::new(TOKEN_OF_THE_SESSION).unwrap());
        let plane = soon(proven(at(&socket), with)).await.unwrap();
        let said = soon(plane.session_list()).await.unwrap_err().to_string();
        assert!(said.starts_with("No komrade daemon running"), "{said}");

        let without = Asks::AsSession("a1b2c3d4".into());
        let stopped = soon(proven(at(&socket), without)).await.map(|_| ());
        let said = stopped.unwrap_err().to_string();
        assert!(said.contains("could not be reached"), "{said}");
    }
}
