//! `komrade stamp`: an agent answers a comment on its code, or says that it did what that asks.

use std::path::PathBuf;
use std::str::FromStr;

use clap::Args;
use komrade_kernel::{BranchName, BranchNameError, Repository, RepositoryError};
use komrade_machine::prelude::*;
use komrade_review_client::{Given, NamedThread, ReplyToThread, ResolveThread, Words, WrittenText};

use crate::error::CmdError;
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::{ControlPlane, SocketArgs};

/// Arguments for `komrade stamp resolve`.
#[derive(Args)]
pub struct StampResolveArgs {
    /// The number of the stamp in the message, as `14`
    pub number: u32,

    /// The change that it is on, as the message names it: `<repository>:<branch>`
    #[arg(long, value_name = "CHANGE")]
    pub change: NamedChange,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade stamp answer`.
#[derive(Args)]
pub struct StampAnswerArgs {
    /// The number of the stamp in the message, as `14`
    pub number: u32,

    /// The change that it is on, as the message names it: `<repository>:<branch>`
    #[arg(long, value_name = "CHANGE")]
    pub change: NamedChange,

    /// What you say to it
    #[arg(
        long,
        conflicts_with = "body_file",
        required_unless_present = "body_file"
    )]
    pub body: Option<String>,

    /// The file that holds what you say, or `-` for the standard input
    #[arg(long)]
    pub body_file: Option<PathBuf>,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// A change as it is typed: `github.com/acme/gadgets:fix-inbox`. No branch has a colon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedChange {
    repository: Repository,
    branch: BranchName,
}

/// What can be wrong with a [`NamedChange`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NamedChangeError {
    #[error("a change is its repository and its branch, as `github.com/acme/gadgets:fix-inbox`")]
    NoBranch,
    #[error("{error}")]
    Repository { error: RepositoryError },
    #[error("{error}")]
    Branch { error: BranchNameError },
}

impl FromStr for NamedChange {
    type Err = NamedChangeError;

    fn from_str(text: &str) -> std::result::Result<Self, Self::Err> {
        let (repository, branch) = text.rsplit_once(':').ok_or(NamedChangeError::NoBranch)?;
        let repository = repository.parse();
        let repository = repository.map_err(|error| NamedChangeError::Repository { error })?;
        let branch = BranchName::new(branch).map_err(|error| NamedChangeError::Branch { error })?;
        Ok(Self { repository, branch })
    }
}

/// Answer a stamp, where it stands on the code. It stays open. The same answer twice in a row is there once.
pub async fn stamp_answer(args: StampAnswerArgs) -> Result<(), CmdError> {
    let body = super::radio::body(args.body, args.body_file)?;
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    println!(
        "{}",
        answered(&daemon, args.change, args.number, body).await?
    );
    Ok(())
}

async fn answered(
    daemon: &ControlPlane,
    change: NamedChange,
    number: u32,
    body: String,
) -> Result<String, CmdError> {
    let reply = ReplyToThread {
        repository: change.repository,
        branch: change.branch.to_string(),
        named: NamedThread::Comment(number),
        words: Words {
            text: WrittenText::new(body),
            given: Given::Typed,
        },
    };
    let sent = daemon.review().reply(reply).await;
    let answer = sent.map_err(|error| daemon.unsent(&error))?;
    answer.map_err(|refused| CmdError::failed(refused.to_string()))?;
    Ok(format!("Your answer is at {number}, which stays open."))
}

/// Mark a stamp as resolved. Said twice, it stays so.
pub async fn stamp_resolve(args: StampResolveArgs) -> Result<(), CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    println!("{}", resolved(&daemon, args.change, args.number).await?);
    Ok(())
}

async fn resolved(
    daemon: &ControlPlane,
    change: NamedChange,
    number: u32,
) -> Result<String, CmdError> {
    let resolve = ResolveThread {
        repository: change.repository,
        branch: change.branch.to_string(),
        named: NamedThread::Comment(number),
    };
    let sent = daemon.review().resolve_thread(resolve).await;
    let answer = sent.map_err(|error| daemon.unsent(&error))?;
    answer.map_err(|refused| CmdError::failed(refused.to_string()))?;
    Ok(format!("{number} is resolved."))
}

#[cfg(test)]
mod tests {
    use komrade_review_client::DraftError;
    use komrade_sessions_client::Token;

    use super::*;
    use crate::local_daemon::fake::{Answers, FakeDaemon, TOKEN_OF_THE_SESSION};
    use crate::local_daemon::tests::soon;

    #[test]
    fn a_change_is_its_repository_and_its_branch() {
        let change: NamedChange = "git.example.com/acme/gadgets:fix/inbox".parse().unwrap();
        assert_eq!(
            change.repository.to_string(),
            "git.example.com/acme/gadgets"
        );
        assert_eq!(change.branch.as_str(), "fix/inbox");

        let refused = |text: &str| text.parse::<NamedChange>().unwrap_err();
        assert_eq!(refused("gadgets#104"), NamedChangeError::NoBranch);
        let no_owner = refused("gadgets:fix-inbox");
        assert!(matches!(no_owner, NamedChangeError::Repository { .. }));
        let no_branch = refused("github.com/acme/gadgets:");
        assert!(matches!(no_branch, NamedChangeError::Branch { .. }));
    }

    #[tokio::test]
    async fn a_stamp_is_named_by_its_number_and_a_refusal_says_why() {
        let served = FakeDaemon::with(Answers {
            unresolved: Some(DraftError::SentToAnother { comment: 14 }),
            ..Answers::default()
        });
        let asks = Asks::WithToken(Token::new(TOKEN_OF_THE_SESSION).unwrap());
        let daemon = soon(as_who_asks(served.socket(), asks)).await.unwrap();

        let change = "github.com/acme/gadgets:fix-inbox".parse().unwrap();
        let refused = soon(resolved(&daemon, change, 14)).await.unwrap_err();

        assert!(
            refused.to_string().contains("not yours to resolve"),
            "{refused}"
        );
        let change = "github.com/acme/gadgets:fix-inbox".parse().unwrap();
        let says = "It runs once.".to_owned();
        let refused = soon(answered(&daemon, change, 14, says)).await;
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains("to answer"), "{refused}");

        let asked = served.asked();
        let reply = asked.iter().find(|it| it.contains("It runs once."));
        assert!(reply.unwrap().contains(r#""comment":14"#), "{asked:?}");
        let asked = asked.iter().find(|it| it.contains("resolve-thread"));
        assert!(asked.unwrap().contains(r#""comment":14"#), "{asked:?}");
    }
}
