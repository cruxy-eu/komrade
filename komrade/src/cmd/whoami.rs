//! `komrade whoami`: whom the daemon takes me for, and what a command asks as.
//!
//! Nobody states their own address. A session shows its token, and whoever shows none is the user of the machine. So a
//! command that an agent runs without a token is caught here: it would speak in my name.

use std::ffi::OsString;

use clap::Args;
use komrade_agents::AgentCli;
use komrade_agents::environment::{SESSION, TOKEN};
use komrade_fleet_client::Directory;
use komrade_kernel::{Address, FactoryName, KomradeName, ProjectName, WorkspaceAddress};
use komrade_machine::prelude::*;
use komrade_sessions_client::{Actor, SessionId, Token};
use serde::Serialize;

use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::fmt::output::OutputFormat;

/// What is said of a session without an address. The daemon does not say which of the two it is.
const NO_ADDRESS: &str = "a session that has no address: it is in no workspace, or it was given no name and its \
                          terminal has one that no address can hold";

/// Arguments for `komrade whoami`.
#[derive(Args)]
pub struct WhoamiArgs {
    /// Output format: `name` prints the address alone
    #[arg(short, long, value_enum, default_value = "table")]
    pub output: OutputFormat,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

pub async fn whoami(args: WhoamiArgs) -> Result<(), CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    let who = who_asks(&daemon).await?;
    let printed = match args.output {
        OutputFormat::Table => who.in_words(),
        OutputFormat::Json => serde_json::to_string_pretty(&who)
            .or_raise(|| CmdError::failed("Failed to print who you are"))?,
        OutputFormat::Name => who.address_alone()?,
    };
    println!("{printed}");
    Ok(())
}

/// As whom a command asks, by the environment that it runs in.
#[derive(Debug, PartialEq, Eq)]
enum Asks {
    /// As the session whose token this is.
    WithToken(Token),
    /// As this session, whose token the daemon gives: its agent started without one, or keeps from its commands what
    /// looks like a secret.
    AsSession(SessionId),
    /// As the user of the machine.
    Me,
}

impl Asks {
    fn from_env() -> Result<Self, CmdError> {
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

/// The daemon, asked as `asks`.
async fn as_who_asks(args: SocketArgs, asks: Asks) -> Result<ControlPlane, CmdError> {
    let token = match asks {
        Asks::Me => return ControlPlane::at(args),
        Asks::WithToken(token) => token,
        Asks::AsSession(session) => {
            let daemon = ControlPlane::at(args.clone())?;
            let taken = daemon.sessions().take_session_token(session).await;
            taken
                .map_err(|error| daemon.unread_answer(&error))?
                .map_err(|refused| {
                    CmdError::failed(format!("komrade does not know who asks: {refused}"))
                })?
                .token
        }
    };
    ControlPlane::showing(args, token)
}

/// Who asks, as `komrade whoami -o json` prints it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Who {
    /// `null` for a session that has none.
    address: Option<Address>,
    #[serde(skip_serializing_if = "Option::is_none")]
    workspace: Option<WorkspaceAddress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<ProjectName>,
    #[serde(skip_serializing_if = "Option::is_none")]
    factory: Option<FactoryName>,
    /// What the user of the machine is called.
    me: KomradeName,
}

async fn who_asks(daemon: &ControlPlane) -> Result<Who, CmdError> {
    let actor = daemon.sessions().who_am_i().await;
    let actor = actor
        .map_err(|error| daemon.unread_answer(&error))?
        .map_err(|error| CmdError::failed(error.to_string()))?;
    Ok(Who::of(actor, daemon.fleet_directory().await?))
}

impl Who {
    fn of(actor: Actor, fleet: Directory) -> Self {
        let (address, workspace) = match actor {
            Actor::Me => {
                let name = fleet.me.clone();
                (Some(Address::Name { name }), None)
            }
            Actor::Session { address, .. } => {
                let workspace = address.as_ref().map(|it| it.workspace.clone());
                (address.map(Address::from), workspace)
            }
        };
        let project = workspace.as_ref().map(|it| it.project.clone());
        let factory = project
            .as_ref()
            .and_then(|project| fleet.project(project))
            .map(|project| project.factory.clone());
        Self {
            address,
            workspace,
            project,
            factory,
            me: fleet.me,
        }
    }

    fn address_in_words(&self) -> String {
        match &self.address {
            Some(address) => address.to_string(),
            None => NO_ADDRESS.to_owned(),
        }
    }

    /// For a script, which would take the words for an address.
    fn address_alone(&self) -> Result<String, CmdError> {
        let address = self.address.as_ref().map(ToString::to_string);
        address.ok_or_raise(|| CmdError::failed(NO_ADDRESS))
    }

    fn in_words(&self) -> String {
        let mut lines = vec![self.address_in_words()];
        if let Some(workspace) = &self.workspace {
            lines.push(format!("  workspace  {workspace}"));
        }
        if let Some(project) = &self.project {
            let factory = self.factory.as_ref();
            let of = factory.map(|factory| format!(", of the factory {factory}"));
            lines.push(format!("  project    {project}{}", of.unwrap_or_default()));
        }
        let is_me = matches!(self.address, Some(Address::Name { .. }));
        if !is_me {
            lines.push(format!("  the user   {}", self.me));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use komrade_fleet_client::Project;
    use komrade_sessions_client::Place;
    use serde_json::json;

    use super::*;
    use crate::cmd::local_daemon::tests::{OlderDaemon, at, soon};
    use crate::cmd::scripted_daemon::{
        Scripted, ScriptedDaemon, TOKEN_OF_THE_SESSION, empty_fleet, session_in,
    };

    const WORKSPACE: &str = "kp/0.19/main";

    fn fleet() -> Directory {
        Directory {
            projects: vec![Project {
                name: "kp".parse().unwrap(),
                factory: "acme".parse().unwrap(),
                aliases: vec![],
                repositories: vec![],
                default_repositories: vec![],
                codes: std::collections::BTreeMap::new(),
                directory: None,
            }],
            ..empty_fleet()
        }
    }

    fn daemon(place: Place) -> ScriptedDaemon {
        ScriptedDaemon::with(Scripted {
            session: session_in(place),
            fleet: fleet(),
            ..Scripted::default()
        })
    }

    fn in_workspace() -> Place {
        Place::Workspace {
            workspace: WORKSPACE.parse().unwrap(),
        }
    }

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
    async fn a_session_is_its_address_with_its_workspace_its_project_and_me() {
        let served = daemon(in_workspace());
        let token = Token::new(TOKEN_OF_THE_SESSION).unwrap();

        for asks in [Asks::WithToken(token), Asks::AsSession("a1b2c3d4".into())] {
            let daemon = soon(as_who_asks(served.socket(), asks)).await.unwrap();
            let who = soon(who_asks(&daemon)).await.unwrap();

            assert_eq!(
                who.in_words(),
                "login@kp/0.19/main\n  workspace  kp/0.19/main\n  project    kp, of the factory acme\n  the user   tom"
            );
            assert_eq!(
                serde_json::to_value(&who).unwrap(),
                json!({
                    "address": "login@kp/0.19/main",
                    "workspace": WORKSPACE,
                    "project": "kp",
                    "factory": "acme",
                    "me": "tom",
                })
            );
        }
    }

    #[tokio::test]
    async fn my_shell_is_me_and_a_free_session_has_no_address() {
        let served = daemon(Place::Free);

        let mine = soon(as_who_asks(served.socket(), Asks::Me)).await.unwrap();
        let mine = soon(who_asks(&mine)).await.unwrap();
        let free = Asks::AsSession("a1b2c3d4".into());
        let free = soon(as_who_asks(served.socket(), free)).await.unwrap();
        let free = soon(who_asks(&free)).await.unwrap();

        assert_eq!(mine.in_words(), "tom");
        assert_eq!(
            serde_json::to_value(&mine).unwrap(),
            json!({ "address": "tom", "me": "tom" })
        );
        assert_eq!(
            serde_json::to_value(&free).unwrap(),
            json!({ "address": null, "me": "tom" })
        );
        assert!(free.in_words().starts_with("a session that has no address"));
        assert_eq!(mine.address_alone().unwrap(), "tom");
        let refused = free.address_alone().unwrap_err().to_string();
        assert!(refused.contains("has no address"), "{refused}");
    }

    #[tokio::test]
    async fn a_token_that_does_not_hold_is_nobody_and_never_me() {
        let served = daemon(in_workspace());
        let asks = Asks::WithToken(Token::new("a1b2c3d4.forged").unwrap());

        let daemon = soon(as_who_asks(served.socket(), asks)).await.unwrap();
        let refused = soon(who_asks(&daemon)).await;

        let said = refused.unwrap_err().to_string();
        assert!(said.contains("does not know who asks"), "{said}");
        assert!(!said.contains("forged"), "{said}");
    }

    #[tokio::test]
    async fn a_daemon_from_before_it_is_said_to_be_older() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _server = OlderDaemon::default().listen(&socket);

        let as_session = Asks::AsSession("a1b2c3d4".into());
        let refused = soon(as_who_asks(at(&socket), as_session)).await;
        let said = refused.err().expect("it is refused").to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");

        let mine = soon(as_who_asks(at(&socket), Asks::Me)).await.unwrap();
        let said = soon(who_asks(&mine)).await.unwrap_err().to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");
    }
}
