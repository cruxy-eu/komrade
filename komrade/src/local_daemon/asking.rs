//! As whom a command asks the daemon.
//!
//! Nobody states their own address. A session shows its token, and whoever shows none is the user of the machine. So a
//! command that an agent runs without a token is caught here: it would speak in my name.

use std::ffi::OsString;

use komrade_agents::AgentCli;
use komrade_agents::environment::{SESSION, TOKEN};
use komrade_control_client::SendError;
use komrade_machine::prelude::*;
use komrade_sessions_client::{SessionId, Token};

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

/// The daemon, asked as `asks`.
pub async fn as_who_asks(args: SocketArgs, asks: Asks) -> Result<ControlPlane, CmdError> {
    let token = match asks {
        Asks::Me => return ControlPlane::at(args),
        Asks::WithToken(token) => token,
        Asks::AsSession(session) => {
            let daemon = ControlPlane::at(args.clone())?;
            let taken = daemon.sessions().take_session_token(session).await;
            taken
                .map_err(|error| match &*error {
                    SendError::Unreachable => not_reached_by_an_agent(&daemon),
                    error => daemon.unread_answer(error),
                })?
                .map_err(|refused| {
                    CmdError::failed(format!("komrade does not know who asks: {refused}"))
                })?
                .token
        }
    };
    ControlPlane::showing(args, token)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
