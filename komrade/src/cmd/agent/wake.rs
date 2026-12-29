//! How an agent whose turn is over begins one for its mail.

use std::path::PathBuf;

use backon::{BackoffBuilder as _, ExponentialBuilder};
use komrade_agents::{AgentCli, ConversationId, wake_text};
use komrade_walkie_talkie_client::{AgentProcess, DeliveryError, WaitToWake, Wake};

use super::waiting::{NotNow, ROUND_WITHIN, may_be_back, pauses};
use crate::local_daemon::asking::{Asks, as_who_asks};

/// Waits next to an agent that does nothing, for as long as that takes.
pub struct WaitsToWake {
    wait: WaitToWake,
    socket: PathBuf,
    asks: Asks,
    /// After how long it asks a daemon again that is away, or cannot say.
    pauses: ExponentialBuilder,
}

/// What came of one question.
enum Round {
    Wakes(String),
    AskAgain,
    Ends,
}

impl WaitsToWake {
    /// A process that began at `since`, by the clock of [`now`](komrade_machine::agent_files::now).
    pub fn new(
        agent: AgentProcess,
        conversation: &ConversationId,
        since: u64,
        socket: PathBuf,
        asks: Asks,
    ) -> Self {
        Self {
            wait: WaitToWake {
                agent,
                conversation: conversation.as_str().to_owned(),
                since,
            },
            socket,
            asks,
            pauses: pauses(),
        }
    }

    /// What wakes the agent, for it to read. `None` when this one is not to wait any more.
    pub async fn text(&self, cli: AgentCli) -> Option<String> {
        let mut pauses = self.pauses.build();
        loop {
            let round = tokio::time::timeout(ROUND_WITHIN, self.round()).await;
            match round.unwrap_or(Err(NotNow)) {
                Ok(Round::Wakes(address)) => return Some(wake_text(cli, &address)),
                Ok(Round::Ends) => return None,
                Ok(Round::AskAgain) => pauses = self.pauses.build(),
                Err(NotNow) => tokio::time::sleep(pauses.next()?).await,
            }
        }
    }

    async fn round(&self) -> Result<Round, NotNow> {
        // The daemon may be another one since the last time, so nothing of the connection is kept.
        let daemon = as_who_asks(Some(self.socket.clone()).into(), self.asks.clone()).await;
        let mail = daemon.map_err(|_| NotNow)?.walkie_talkie_that_waits();
        match mail.wait_to_wake(&self.wait).await {
            Ok(Ok(Wake::Now { address })) => Ok(Round::Wakes(address.to_string())),
            Ok(Ok(Wake::NotYet)) => Ok(Round::AskAgain),
            Ok(Ok(Wake::LetGo) | Err(DeliveryError::NotASession)) => Ok(Round::Ends),
            // Who the agent is may be known in a moment, and a session may get an address.
            Ok(Err(
                DeliveryError::NotItsAgent
                | DeliveryError::AgentNotKnown { .. }
                | DeliveryError::Mail { .. },
            )) => Err(NotNow),
            Err(error) => may_be_back(&error, Round::Ends),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::path::Path;
    use std::process::Command;
    use std::time::Duration;

    use komrade_sessions_client::{Place, Token};

    use super::*;
    use crate::local_daemon::fake::{Answers, FakeDaemon, Mail, TOKEN_OF_THE_SESSION, session_in};
    use crate::local_daemon::tests::soon;

    /// What an agent is woken with by a daemon that answers `wakes`, one after the other, and what that was asked.
    async fn woken(
        wakes: Vec<std::result::Result<Wake, DeliveryError>>,
    ) -> (Option<String>, Vec<String>) {
        let mail = Mail {
            wakes,
            ..Mail::default()
        };
        woken_by(Some(mail)).await
    }

    async fn woken_by(mail: Option<Mail>) -> (Option<String>, Vec<String>) {
        let daemon = FakeDaemon::with(Answers {
            session: session_in(Place::Workspace {
                workspace: "kp/main".parse().unwrap(),
            }),
            mail,
            ..Answers::default()
        });
        let agent = AgentProcess {
            run: "one".to_owned(),
            process: 31,
        };
        let waits = WaitsToWake {
            pauses: ExponentialBuilder::default()
                .with_min_delay(Duration::from_millis(1))
                .with_max_delay(Duration::from_millis(5))
                .without_max_times(),
            ..WaitsToWake::new(
                agent,
                &ConversationId::new("7c41e0b2").unwrap(),
                4711,
                daemon.socket().socket.unwrap(),
                Asks::WithToken(Token::new(TOKEN_OF_THE_SESSION).unwrap()),
            )
        };
        let text = soon(waits.text(AgentCli::Claude)).await;
        (text, daemon.asked())
    }

    fn now() -> std::result::Result<Wake, DeliveryError> {
        Ok(Wake::Now {
            address: "claude@kp/main".parse().unwrap(),
        })
    }

    #[tokio::test]
    async fn it_asks_again_until_the_agent_is_to_wake_also_when_the_daemon_could_not_say() {
        let away = DeliveryError::AgentNotKnown {
            reason: "the disk is gone".to_owned(),
        };
        let (text, asked) = woken(vec![
            Ok(Wake::NotYet),
            Err(away),
            Err(DeliveryError::NotItsAgent),
            now(),
        ])
        .await;

        assert!(text.unwrap().contains("claude@kp/main"));
        let waits = asked.iter().filter(|it| it.contains(r#""since":4711"#));
        assert_eq!(waits.count(), 4, "{asked:?}");
    }

    #[tokio::test]
    async fn a_daemon_that_serves_no_mail_is_not_asked_again() {
        let (text, _) = woken_by(None).await;

        assert_eq!(text, None);
    }

    /// What the hook of the plugin that wakes exits with and says, when `program` is the komrade that it runs.
    fn hook(program: &Path) -> (Option<i32>, String) {
        let mut plugin = AgentCli::Claude.plugin().iter();
        let hooks = plugin.find(|it| it.path == "hooks/hooks.json").unwrap();
        let hooks: serde_json::Value = serde_json::from_str(hooks.text).unwrap();
        let mut at_the_end = hooks["hooks"]["Stop"][0]["hooks"]
            .as_array()
            .unwrap()
            .iter();
        let wakes = at_the_end.find(|it| it["asyncRewake"] == true).unwrap();
        let ran = Command::new("sh")
            .arg("-c")
            .arg(wakes["command"].as_str().unwrap())
            .env("KOMRADE_BIN", program)
            .output()
            .unwrap();
        assert!(ran.stdout.is_empty());
        (ran.status.code(), String::from_utf8(ran.stderr).unwrap())
    }

    /// Claude Code wakes the agent for the exit code 2 alone, which is also that of a program that does not know its
    /// arguments: with such a komrade each turn would begin the next one.
    #[test]
    fn only_a_text_of_komrade_wakes_the_agent() {
        let dir = tempfile::tempdir().unwrap();
        let program = |name: &str, script: &str| {
            let path = dir.path().join(name);
            let mut file = OpenOptions::new();
            let file = file.create(true).write(true).mode(0o755).open(&path);
            write!(file.unwrap(), "#!/bin/sh\n{script}\n").unwrap();
            path
        };

        let text = "From komrade: it's $(here)";
        let says = program("says", &format!("cat <<'END'\n{text}\nEND"));
        assert_eq!(hook(&says), (Some(2), format!("{text}\n")));

        let nothing = (Some(0), String::new());
        for (name, script) in [
            ("let-go", "exit 0"),
            ("older", "echo 'unexpected argument' >&2; exit 2"),
            ("fails", "echo x; exit 2"),
        ] {
            assert_eq!(hook(&program(name, script)), nothing, "{name}");
        }
        assert_eq!(hook(&dir.path().join("gone")), nothing);
    }

    #[tokio::test]
    async fn one_that_is_let_go_wakes_nobody() {
        for last in [Ok(Wake::LetGo), Err(DeliveryError::NotASession)] {
            let (text, _) = woken(vec![Ok(Wake::NotYet), last]).await;
            assert_eq!(text, None);
        }
    }
}
